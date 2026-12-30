//! WebKitGTK as `Webkit` drives it. wry makes the view, gpui-webview places it and turns GTK's loop.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ade_host::shell::{Url, task};
use ade_host::view::{Cookie, Frame, Heard, Listener, SameSite};
use gpui_kit::AsyncApp;
use gtk::cairo::ImageSurface;
use gtk::gdk::EventType;
use gtk::gdk::ffi as gdk;
use gtk::gio::{Cancellable, IOErrorEnum, ResolverError, TlsError};
use gtk::glib::translate::ToGlibPtr as _;
use gtk::glib::{self, SignalHandlerId};
use gtk::prelude::*;
use javascriptcore::ValueExt as _;
use serde_json::{Value, json};
use webkit2gtk::{
    BackForwardListExt as _, CookieManagerExt as _, DownloadExt as _, FileChooserRequestExt as _, JavascriptError, LoadEvent, NavigationPolicyDecision, NavigationPolicyDecisionExt as _, NetworkError,
    PermissionRequestExt as _, PolicyDecisionExt as _, PolicyDecisionType, PolicyError, ResponsePolicyDecision, ResponsePolicyDecisionExt as _, ScriptDialog, ScriptDialogType, SettingsExt as _,
    SnapshotOptions, SnapshotRegion, URIRequestExt as _, URIResponseExt as _, UserContentInjectedFrames, UserContentManager, UserContentManagerExt as _, UserScript, UserScriptInjectionTime,
    WebContextExt as _, WebInspectorExt as _, WebResourceExt as _, WebView, WebViewExt as _, WebsiteDataManagerExt as _, WebsiteDataManagerExtManual as _, WebsiteDataTypes,
};
use wry::{WebContext, WebViewBuilder, WebViewExtUnix as _};

use super::webkit::{Answer, Button, Clip, DialogAnswer, Failed, FilesAnswer, KeyPress, Kind, Native, Outside, Pointer, Press, Webkit};

type Allows = Arc<dyn Fn(&Url) -> bool + Send + Sync>;

thread_local! {
    /// The context of each profile: two over one folder would write over each other.
    static CONTEXTS: RefCell<HashMap<PathBuf, &'static RefCell<WebContext>>> = RefCell::default();
}

fn folder(profile: &Path) -> PathBuf {
    profile.join("webkit")
}

/// gpui-webview does this too, but only with the first view, and a profile's context panics without GTK.
pub fn start_gtk() -> Result<(), String> {
    if gtk::is_initialized_main_thread() {
        return Ok(());
    }
    gtk::gdk::set_allowed_backends("x11");
    gtk::init().map_err(|error| error.to_string())
}

/// Lets a page without scripts answer the end to end tests: its own markup still runs none.
#[cfg(feature = "driver")]
pub fn answers(view: &wry::WebView) {
    if let Some(settings) = webkit2gtk::WebViewExt::settings(&view.webview()).filter(|settings| !settings.enables_javascript()) {
        settings.set_enable_javascript_markup(false);
        settings.set_enable_javascript(true);
    }
}

pub fn builder<'a>(profile: Option<&Path>) -> Result<WebViewBuilder<'a>, String> {
    let builder = match profile {
        Some(profile) => {
            start_gtk()?;
            let folder = folder(profile);
            let context = CONTEXTS.with_borrow_mut(|contexts| *contexts.entry(folder.clone()).or_insert_with(|| Box::leak(Box::new(RefCell::new(WebContext::new(Some(folder)))))));
            // SAFETY: it lives as long as the program, on this thread, and a builder is used up before the next is made.
            WebViewBuilder::new_with_web_context(unsafe { &mut *context.as_ptr() })
        }
        None => WebViewBuilder::new().with_incognito(true),
    };
    Ok(builder.with_focused(false))
}

pub fn engine(view: &wry::WebView, allows: Allows, heard: Listener, cx: AsyncApp, outside: impl Fn(Outside) + 'static) -> Result<Rc<Webkit>, String> {
    Ok(Webkit::new(heard, cx, outside, |engine| Box::new(Linux::new(view.webview(), allows, engine))))
}

pub fn forget(profile: &Path) {
    let folder = folder(profile);
    CONTEXTS.with_borrow_mut(|contexts| contexts.remove(&folder));
    if let Err(error) = std::fs::remove_dir_all(&folder)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("ade: a removed browser profile's data is still there: {error}");
    }
}

/// What of the page the signals of its view keep.
struct Watched {
    engine: Weak<Webkit>,
    allows: Allows,
    /// A load that has not committed.
    under_way: RefCell<Option<Url>>,
    committed: RefCell<String>,
}

pub struct Linux {
    view: WebView,
    engine: Weak<Webkit>,
    /// The scripts' handlers, by world and name.
    names: RefCell<Vec<(String, &'static str)>>,
    /// The worlds a script of ours keeps: WebKitGTK drops a world, with all it holds, after a call into it.
    worlds: RefCell<HashSet<String>>,
    downloads: Option<(webkit2gtk::WebContext, SignalHandlerId)>,
    /// The file chooser on screen, which GTK does not hold itself.
    chooser: Rc<RefCell<Option<gtk::FileChooserNative>>>,
}

const NEVER: Option<&Cancellable> = None;

fn address(view: &WebView) -> Option<Url> {
    Url::parse(&view.uri()?).ok()
}

/// A load another one replaced, one the user stopped, or one that was refused.
fn is_cancelled(error: &glib::Error) -> bool {
    error.matches(NetworkError::Cancelled) || error.matches(PolicyError::FrameLoadInterruptedByPolicyChange)
}

/// Why a load failed, named as Chromium does like in mac.rs; WebKit's words for the rest.
fn reason(error: &glib::Error) -> String {
    let name = match error.kind::<IOErrorEnum>() {
        Some(IOErrorEnum::ConnectionRefused) => "CONNECTION_REFUSED",
        Some(IOErrorEnum::BrokenPipe) => "CONNECTION_CLOSED",
        Some(IOErrorEnum::TimedOut) => "TIMED_OUT",
        Some(IOErrorEnum::HostNotFound) => "NAME_NOT_RESOLVED",
        Some(IOErrorEnum::NetworkUnreachable) => "INTERNET_DISCONNECTED",
        _ if error.is::<ResolverError>() => "NAME_NOT_RESOLVED",
        _ if error.matches(TlsError::BadCertificate) => "CERT_AUTHORITY_INVALID",
        _ if error.is::<TlsError>() => "SSL_PROTOCOL_ERROR",
        _ => return error.message().into(),
    };
    format!("net::ERR_{name}")
}

fn failure(error: glib::Error) -> Failed {
    let text = error.message().to_string();
    if error.matches(JavascriptError::ScriptFailed) { Failed::Script(text) } else { Failed::Other(text) }
}

/// Says that the load of `url` failed.
fn lost(engine: &Webkit, url: Url, reason: &str) {
    engine.protocol("Network.loadingFailed", json!({ "requestId": "", "type": "Document", "errorText": reason }));
    engine.hear(Heard::Frame(Frame::NavigationFailed { url }));
    engine.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: false }));
}

impl Watched {
    fn hear(&self, heard: Heard) {
        if let Some(engine) = self.engine.upgrade() {
            engine.hear(heard);
        }
    }

    /// Whether the page may go on; the signal does not say which frame it is about.
    fn decided(&self, decision: &webkit2gtk::PolicyDecision, kind: PolicyDecisionType) -> bool {
        if kind == PolicyDecisionType::Response {
            let supported = decision.downcast_ref::<ResponsePolicyDecision>().is_none_or(|response| response.is_mime_type_supported());
            if !supported {
                // It comes back as a download, which is refused there.
                decision.download();
            }
            return !supported;
        }
        let request = decision.downcast_ref::<NavigationPolicyDecision>().and_then(|decision| decision.navigation_action()).and_then(|action| action.request());
        let Some(url) = request.and_then(|request| request.uri()).and_then(|url| Url::parse(&url).ok()) else { return false };
        // A frame is filled from these, and the page itself cannot leave for them.
        if kind != PolicyDecisionType::NavigationAction || matches!(url.scheme(), "about" | "data" | "blob") || (self.allows)(&url) {
            return false;
        }
        decision.ignore();
        self.hear(Heard::Blocked(url));
        true
    }

    fn changed(&self, view: &WebView, event: LoadEvent) {
        let url = address(view);
        match event {
            LoadEvent::Started | LoadEvent::Redirected => {
                *self.under_way.borrow_mut() = url.clone();
                if let Some(url) = url {
                    self.hear(Heard::Frame(Frame::NavigationStarted { url }));
                }
            }
            LoadEvent::Committed => {
                let asked = self.under_way.take();
                let (Some(url), Some(engine)) = (url, self.engine.upgrade()) else { return };
                // WebKitGTK 2.52 puts a blank page in the place of one at a port it refuses, without an error.
                if url.as_str() == "about:blank"
                    && let Some(asked) = asked.filter(|asked| *asked != url)
                {
                    return lost(&engine, asked, "net::ERR_UNSAFE_PORT");
                }
                *self.committed.borrow_mut() = url.to_string();
                engine.committed(url.as_str());
                engine.hear(Heard::Frame(Frame::DocumentCommitted { url }));
            }
            _ => *self.under_way.borrow_mut() = None,
        }
    }

    fn moved(&self, view: &WebView) {
        let Some(url) = address(view).filter(|_| self.under_way.borrow().is_none() && !view.is_loading()) else { return };
        let moved = {
            let known = self.committed.borrow();
            !known.is_empty() && *known != url.as_str()
        };
        if moved {
            *self.committed.borrow_mut() = url.to_string();
            self.hear(Heard::Frame(Frame::AddressChanged { url }));
            self.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: false }));
        }
    }

    fn failed(&self, at: LoadEvent, url: &str, error: &glib::Error) {
        // A port WebKit refuses fails without a start.
        let unsaid = self.under_way.take().is_none() && at == LoadEvent::Started;
        let Some(engine) = self.engine.upgrade() else { return };
        let Some(url) = Url::parse(url).ok().filter(|_| !is_cancelled(error)) else {
            return engine.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: false }));
        };
        if unsaid {
            engine.hear(Heard::Frame(Frame::NavigationStarted { url: url.clone() }));
        }
        lost(&engine, url, &reason(error));
    }

    /// Whether the dialog waits for the host; WebKit shows it itself otherwise.
    fn asked(&self, dialog: &ScriptDialog) -> bool {
        let Some(engine) = self.engine.upgrade().filter(|engine| engine.is_quiet()) else { return false };
        let kind = match dialog.dialog_type() {
            ScriptDialogType::Confirm => Kind::Confirm,
            ScriptDialogType::Prompt => Kind::Prompt,
            ScriptDialogType::BeforeUnloadConfirm => Kind::BeforeUnload,
            _ => Kind::Alert,
        };
        let default = if kind == Kind::Prompt { dialog.prompt_get_default_text().unwrap_or_default() } else { Default::default() };
        // The page waits until its dialog closes.
        let held = dialog.clone();
        let answer = move |accepted: bool, text: Option<String>| {
            match kind {
                Kind::Alert => {}
                Kind::Prompt if accepted => held.prompt_set_text(&text.unwrap_or_default()),
                Kind::Prompt => {}
                Kind::Confirm | Kind::BeforeUnload => held.confirm_set_confirmed(accepted),
            }
            held.close();
        };
        engine.asked(kind, &dialog.message().unwrap_or_default(), &default, Box::new(answer));
        true
    }
}

impl Linux {
    pub fn new(view: WebView, allows: Allows, engine: Weak<Webkit>) -> Linux {
        let watched = Rc::new(Watched { engine: engine.clone(), allows, under_way: RefCell::default(), committed: RefCell::default() });
        if let Some(settings) = webkit2gtk::WebViewExt::settings(&view) {
            settings.set_enable_developer_extras(true);
        }
        if let Some(inspector) = view.inspector() {
            // Beside the page there is no room for it. WebKitGTK loses one that is let go of before it was attached.
            inspector.connect_attach(|inspector| {
                let inspector = inspector.clone();
                glib::idle_add_local_once(move || inspector.detach());
                false
            });
        }
        let on = watched.clone();
        view.connect_decide_policy(move |_, decision, kind| on.decided(decision, kind));
        let on = watched.clone();
        view.connect_load_changed(move |view, event| on.changed(view, event));
        let on = watched.clone();
        view.connect_load_failed(move |_, at, url, error| {
            on.failed(at, url, error);
            // No page of WebKit's own in its place.
            true
        });
        let on = watched.clone();
        view.connect_uri_notify(move |view| on.moved(view));
        let on = watched.clone();
        view.connect_is_loading_notify(move |view| {
            // A load that ends before it committed failed, which `failed` says after what failed.
            if view.is_loading() || on.under_way.borrow().is_none() {
                on.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: view.is_loading() }));
            }
        });
        let on = watched.clone();
        view.connect_title_notify(move |view| on.hear(Heard::Title(webkit2gtk::WebViewExt::title(view).unwrap_or_default().into())));
        let on = watched.clone();
        view.connect_create(move |_, action| {
            if let Some(url) = action.request().and_then(|request| request.uri()).and_then(|url| Url::parse(&url).ok()) {
                on.hear(Heard::Popup(url));
            }
            None
        });
        // The engine leaves a mouse's thumb buttons to the app.
        view.connect_button_release_event(|view, event| {
            match event.button() {
                8 => view.go_back(),
                9 => view.go_forward(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        if let Some(window) = view.toplevel() {
            // WebKit sends a key the page left alone once more, and takes the next one for it unless it comes back.
            let page = view.downgrade();
            window.connect_event(move |_, event| {
                let Some(page) = page.upgrade().filter(|_| event.event_type() == EventType::KeyPress && event.as_ref().send_event != 0) else { return glib::Propagation::Proceed };
                // SAFETY: the event GTK hands around, which outlives the call.
                unsafe { press_key(&page, std::ptr::from_ref::<gdk::GdkEventAny>(event.as_ref()).cast_mut().cast()) };
                glib::Propagation::Stop
            });
        }
        view.connect_permission_request(|_, request| {
            request.deny();
            true
        });
        let on = watched.clone();
        view.connect_script_dialog(move |_, dialog| on.asked(dialog));
        let on = watched.clone();
        view.connect_run_file_chooser(move |_, request| {
            let Some(engine) = on.engine.upgrade() else { return false };
            let request = request.clone();
            let multiple = request.selects_multiple();
            let answer = move |files: Option<Vec<PathBuf>>| match files {
                Some(files) => request.select_files(&files.iter().filter_map(|file| file.to_str()).collect::<Vec<_>>()),
                None => request.cancel(),
            };
            engine.chooses(multiple, false, Box::new(answer));
            true
        });
        let on = watched.clone();
        view.connect_web_process_terminated(move |_, _| {
            *on.under_way.borrow_mut() = None;
            if let Some(engine) = on.engine.upgrade() {
                engine.let_go();
                engine.protocol("Inspector.targetCrashed", json!({}));
                engine.hear(Heard::Frame(Frame::RendererTerminated));
            }
        });
        // The context tells of the downloads of all its pages.
        let of = view.downgrade();
        let downloads = webkit2gtk::WebViewExt::context(&view).map(|context| {
            let id = context.connect_download_started(move |_, download| {
                if of.upgrade().is_none_or(|view| download.web_view().as_ref() != Some(&view)) {
                    return;
                }
                download.cancel();
                if let Some(url) = download.request().and_then(|request| request.uri()).and_then(|url| Url::parse(&url).ok()) {
                    watched.hear(Heard::Download(url));
                }
            });
            (context, id)
        });
        Linux { view, engine, names: RefCell::default(), worlds: RefCell::default(), downloads, chooser: Rc::default() }
    }

    fn keep(&self, world: &str) {
        if !self.worlds.borrow_mut().insert(world.into()) {
            return;
        }
        if let Some(scripts) = self.scripts() {
            scripts.add_script(&UserScript::for_world("", UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::Start, world, &[], &[]));
        }
    }

    fn scripts(&self) -> Option<UserContentManager> {
        self.view.user_content_manager()
    }

    /// Goes on away from WebKit's call with what it answers.
    fn later<T: Send + 'static>(&self, then: impl FnOnce(T) + 'static) -> async_channel::Sender<T> {
        let (send, came) = async_channel::bounded(1);
        if let Some(engine) = self.engine.upgrade() {
            engine.later(async move { came.recv().await.ok() }, move |came| {
                if let Some(came) = came {
                    then(came);
                }
            });
        }
        send
    }

    fn clear(&self, kinds: WebsiteDataTypes, answer: Answer<()>) {
        let Some(data) = self.view.website_data_manager() else { return answer(Err(Failed::Other("The page keeps no data.".into()))) };
        let done = self.later(move |result: Result<(), String>| answer(result.map_err(Failed::Other)));
        data.clear(kinds, glib::TimeSpan(0), NEVER, move |result| drop(done.try_send(result.map_err(|error| error.message().to_string()))));
    }

    fn event(&self, kind: gdk::GdkEventType, fill: impl FnOnce(*mut gdk::GdkEvent, *mut gdk::GdkDevice)) {
        event(&self.view, kind, fill);
    }
}

/// Hands the view a key past its signals: gpui-webview has one that gives the window the keys of a page without the X
/// input focus.
///
/// # Safety
/// `event` is a live key event.
unsafe fn press_key(view: &WebView, event: *mut gdk::GdkEvent) {
    let widget: *mut gtk::ffi::GtkWidget = view.upcast_ref::<gtk::Widget>().to_glib_none().0;
    // SAFETY: every widget starts with its class, and the caller vouches for the event.
    unsafe {
        let class = &*(*widget.cast::<glib::gobject_ffi::GTypeInstance>()).g_class.cast::<gtk::ffi::GtkWidgetClass>();
        let take = if (*event).type_ == gdk::GDK_KEY_PRESS { class.key_press_event } else { class.key_release_event };
        if let Some(take) = take {
            take(widget, event.cast());
        }
    }
}

/// Hands the view an event as if GDK had sent it: `fill` completes one of its kind.
fn event(view: &WebView, kind: gdk::GdkEventType, fill: impl FnOnce(*mut gdk::GdkEvent, *mut gdk::GdkDevice)) {
    let (Some(window), Some(seat)) = (view.window(), view.display().default_seat()) else { return };
    let device = if matches!(kind, gdk::GDK_KEY_PRESS | gdk::GDK_KEY_RELEASE) { seat.keyboard() } else { seat.pointer() };
    let device: *mut gdk::GdkDevice = device.as_ref().map_or(std::ptr::null_mut(), |device| device.to_glib_none().0);
    // SAFETY: the event is made here for this kind and freed here, and every kind starts with these fields; it owns
    // the window it names, so it gets a reference of its own.
    unsafe {
        let event = gdk::gdk_event_new(kind);
        (*event).any.window = window.to_glib_full();
        (*event).any.send_event = 1;
        fill(event, device);
        gdk::gdk_event_set_device(event, device);
        if matches!(kind, gdk::GDK_KEY_PRESS | gdk::GDK_KEY_RELEASE) {
            press_key(view, event);
        } else {
            gtk::ffi::gtk_widget_event(view.upcast_ref::<gtk::Widget>().to_glib_none().0, event);
        }
        gdk::gdk_event_free(event);
    }
}

#[cfg(feature = "driver")]
fn press(view: &WebView, button: u32, x: f64, y: f64) {
    event(view, gdk::GDK_MOTION_NOTIFY, |event, device| {
        // SAFETY: an event of this kind has these fields.
        let motion = unsafe { &mut (*event).motion };
        (motion.x, motion.y, motion.device) = (x, y, device);
    });
    for kind in [gdk::GDK_BUTTON_PRESS, gdk::GDK_BUTTON_RELEASE] {
        event(view, kind, |event, device| {
            // SAFETY: an event of this kind has these fields.
            let pressed = unsafe { &mut (*event).button };
            (pressed.x, pressed.y, pressed.button, pressed.device) = (x, y, button, device);
        });
    }
}

#[cfg(feature = "driver")]
pub fn click(view: &wry::WebView, x: f64, y: f64) {
    press(&view.webview(), 1, x, y);
}

#[cfg(feature = "driver")]
pub fn wheel(view: &wry::WebView, x: f64, y: f64, by: i32) {
    event(&view.webview(), gdk::GDK_SCROLL, |event, device| {
        // SAFETY: an event of this kind has these fields.
        let scroll = unsafe { &mut (*event).scroll };
        // WebKitGTK goes 40 px for a step of the wheel.
        (scroll.x, scroll.y, scroll.direction, scroll.delta_y, scroll.device) = (x, y, gdk::GDK_SCROLL_SMOOTH, f64::from(by) / 40., device);
    });
}

fn held(key: &KeyPress) -> gdk::GdkModifierType {
    let flags = [(key.shift, gdk::GDK_SHIFT_MASK), (key.control, gdk::GDK_CONTROL_MASK), (key.alt, gdk::GDK_MOD1_MASK), (key.meta, gdk::GDK_SUPER_MASK)];
    flags.into_iter().filter(|(on, _)| *on).fold(0, |held, (_, flag)| held | flag)
}

/// GDK's name for a key, from the Windows code the protocol names it with.
fn key_value(key: &KeyPress) -> u32 {
    let mut letters = key.key.chars();
    // A character has the Windows code of its letter, so the special ones are told apart by their longer names.
    if let (Some(letter), None) = (letters.next(), letters.next()) {
        return if u32::from(letter) < 0x100 { letter.into() } else { 0x0100_0000 | u32::from(letter) };
    }
    match key.code {
        13 => 0xff0d,
        27 => 0xff1b,
        9 if key.shift => 0xfe20,
        9 => 0xff09,
        8 => 0xff08,
        46 => 0xffff,
        45 => 0xff63,
        38 => 0xff52,
        40 => 0xff54,
        37 => 0xff51,
        39 => 0xff53,
        33 => 0xff55,
        34 => 0xff56,
        36 => 0xff50,
        35 => 0xff57,
        16 => 0xffe1,
        17 => 0xffe3,
        18 => 0xffe9,
        91 => 0xffeb,
        code @ 112..=123 => 0xffbe + code - 112,
        _ => 0xff_ffff,
    }
}

/// The pixels of a picture, `clip` of them, as a PNG. `ratio` is how many of them make one point.
fn png(width: u32, height: u32, stride: usize, data: &[u8], ratio: f64, clip: Option<Clip>) -> Option<Vec<u8>> {
    let mut picture = image::RgbImage::new(width, height);
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        // Cairo writes a pixel as one number, blue in its lowest byte.
        let at = y as usize * stride + x as usize * 4;
        let [blue, green, red, _] = u32::from_ne_bytes(data.get(at..at + 4)?.try_into().ok()?).to_le_bytes();
        pixel.0 = [red, green, blue];
    }
    let mut picture = image::DynamicImage::ImageRgb8(picture);
    if let Some(clip) = clip {
        let side = |points: f64| (points * ratio).round().max(0.) as u32;
        picture = picture.crop_imm(side(clip.x), side(clip.y), side(clip.width), side(clip.height));
        if (clip.scale - 1.).abs() > 0.001 {
            let scaled = |pixels: u32| ((f64::from(pixels) * clip.scale).round() as u32).max(1);
            picture = picture.resize_exact(scaled(picture.width()), scaled(picture.height()), image::imageops::FilterType::Triangle);
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

impl Native for Linux {
    fn load(&self, url: &Url) {
        self.view.load_uri(url.as_str());
    }

    fn back(&self) {
        self.view.go_back();
    }

    fn forward(&self) {
        self.view.go_forward();
    }

    fn reload(&self) {
        self.view.reload();
    }

    #[cfg(feature = "driver")]
    fn thumb(&self, back: bool, x: f64, y: f64) {
        press(&self.view, if back { 8 } else { 9 }, x, y);
    }

    #[cfg(feature = "driver")]
    fn crash(&self) {
        self.view.terminate_web_process();
    }

    #[cfg(feature = "driver")]
    fn facts(&self) -> (i32, bool) {
        // `web_view` would take the reference nobody holds yet, and close the inspector with it.
        // SAFETY: a getter of the view's inspector, on the main thread.
        let inspected = self.view.inspector().is_some_and(|inspector| unsafe { !webkit2gtk::ffi::webkit_web_inspector_get_web_view(inspector.to_glib_none().0).is_null() });
        (0, inspected)
    }

    fn zoom(&self) -> f64 {
        self.view.zoom_level()
    }

    fn mute(&self, muted: bool) -> Result<bool, String> {
        self.view.set_is_muted(muted);
        Ok(self.view.is_muted())
    }

    fn inspect(&self) {
        if let Some(inspector) = self.view.inspector() {
            inspector.show();
        }
    }

    fn store_cookies(&self, cookies: Vec<Cookie>, answer: async_channel::Sender<Result<Vec<String>, String>>) {
        let Some(store) = self.view.website_data_manager().and_then(|data| data.cookie_manager()) else {
            return drop(answer.try_send(Err("The page keeps no cookies.".into())));
        };
        if cookies.is_empty() {
            return drop(answer.try_send(Ok(Vec::new())));
        }
        let left = Rc::new(Cell::new(cookies.len()));
        let refused = Rc::new(RefCell::new(Vec::new()));
        for cookie in cookies {
            let mut made = soup::Cookie::new(&cookie.name, &cookie.value, cookie.domain.as_deref().unwrap_or(&cookie.host), &cookie.path, -1);
            made.set_secure(cookie.secure);
            made.set_http_only(cookie.http_only);
            match cookie.same_site {
                SameSite::Unspecified => {}
                SameSite::None => made.set_same_site_policy(soup::SameSitePolicy::None),
                SameSite::Lax => made.set_same_site_policy(soup::SameSitePolicy::Lax),
                SameSite::Strict => made.set_same_site_policy(soup::SameSitePolicy::Strict),
            }
            if let Some(expires) = cookie.expires.and_then(|at| glib::DateTime::from_unix_utc(at).ok()) {
                made.set_expires(&expires);
            }
            let (left, refused, answer) = (left.clone(), refused.clone(), answer.clone());
            store.add_cookie(&mut made, NEVER, move |result| {
                if result.is_err() {
                    refused.borrow_mut().push(cookie.host);
                }
                left.set(left.get() - 1);
                if left.get() == 0 {
                    drop(answer.try_send(Ok(refused.take())));
                }
            });
        }
    }

    fn run(&self, world: &str, body: &str, answer: Answer<String>) {
        let world = (!world.is_empty()).then_some(world);
        if let Some(world) = world {
            self.keep(world);
        }
        self.view.call_async_javascript_function(body, None, world, None, NEVER, move |result| {
            answer(result.map(|value| if value.is_string() { value.to_str().into() } else { String::new() }).map_err(failure));
        });
    }

    fn evaluate(&self, source: &str, answer: Answer<Value>) {
        self.view.evaluate_javascript(source, None, None, NEVER, move |result| {
            answer(result.map_err(failure).and_then(|value| {
                if value.is_undefined() {
                    return Ok(Value::Null);
                }
                let text = value.to_json(0).ok_or_else(|| Failed::Other("Object couldn't be returned by value".into()))?;
                serde_json::from_str(&text).map_err(|error| Failed::Other(error.to_string()))
            }));
        });
    }

    fn script(&self, world: &str, source: &str, main_frame: bool) {
        let Some(scripts) = self.scripts() else { return };
        let frames = if main_frame { UserContentInjectedFrames::TopFrame } else { UserContentInjectedFrames::AllFrames };
        let script = if world.is_empty() {
            UserScript::new(source, frames, UserScriptInjectionTime::Start, &[], &[])
        } else {
            UserScript::for_world(source, frames, UserScriptInjectionTime::Start, world, &[], &[])
        };
        scripts.add_script(&script);
    }

    fn listen(&self, world: &str, name: &'static str) {
        let Some(scripts) = self.scripts() else { return };
        self.names.borrow_mut().push((world.into(), name));
        let (engine, of) = (self.engine.clone(), world.to_string());
        scripts.connect_script_message_received(Some(name), move |_, said| {
            if let (Some(engine), Some(said)) = (engine.upgrade(), said.js_value()) {
                engine.told(&of, name, &said.to_str());
            }
        });
        if world.is_empty() {
            scripts.register_script_message_handler(name)
        } else {
            scripts.register_script_message_handler_in_world(name, world)
        };
    }

    fn history(&self) -> (usize, usize) {
        self.view.back_forward_list().map_or((0, 0), |list| (list.back_list().len(), list.forward_list().len()))
    }

    fn reload_fresh(&self) {
        self.view.reload_bypass_cache();
    }

    fn stop(&self) {
        self.view.stop_loading();
    }

    fn picture(&self, clip: Option<Clip>, answer: Answer<Vec<u8>>) {
        let wide = f64::from(self.view.allocated_width().max(1));
        let done = self.later(move |png: Option<Vec<u8>>| answer(png.ok_or_else(|| Failed::Other("The page gave no picture.".into()))));
        self.view.snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, NEVER, move |surface| {
            let Some(surface) = surface.ok().and_then(|surface| ImageSurface::try_from(surface).ok()) else { return drop(done.try_send(None)) };
            let (width, height, stride) = (surface.width() as u32, surface.height() as u32, surface.stride() as usize);
            let mut data = Vec::new();
            let _ = surface.with_data(|pixels| data = pixels.to_vec());
            task::spawn_blocking(move || drop(done.try_send(png(width, height, stride, &data, f64::from(width) / wide, clip))));
        });
    }

    fn pointer(&self, pointer: Pointer) {
        let mask = |button: Button| match button {
            Button::None => 0,
            Button::Left => gdk::GDK_BUTTON1_MASK,
            Button::Middle => gdk::GDK_BUTTON2_MASK,
            Button::Right => gdk::GDK_BUTTON3_MASK,
        };
        let number = match pointer.button {
            Button::Right => 3,
            Button::Middle => 2,
            _ => 1,
        };
        let kind = match (pointer.kind, pointer.clicks) {
            (Press::Move, _) => gdk::GDK_MOTION_NOTIFY,
            (Press::Up, _) => gdk::GDK_BUTTON_RELEASE,
            (Press::Down, _) => gdk::GDK_BUTTON_PRESS,
        };
        let send = |kind: gdk::GdkEventType| {
            self.event(kind, |event, device| {
                // SAFETY: an event of this kind has these fields.
                unsafe {
                    if kind == gdk::GDK_MOTION_NOTIFY {
                        let motion = &mut (*event).motion;
                        (motion.x, motion.y, motion.state, motion.device) = (pointer.x, pointer.y, mask(pointer.held), device);
                    } else {
                        let button = &mut (*event).button;
                        (button.x, button.y, button.button, button.device) = (pointer.x, pointer.y, number, device);
                        // Held until it is let go.
                        button.state = if kind == gdk::GDK_BUTTON_RELEASE { mask(pointer.button) } else { 0 };
                    }
                }
            });
        };
        send(kind);
        // GDK says the second click of two once more, as one of its own.
        match (pointer.kind, pointer.clicks) {
            (Press::Down, 2) => send(gdk::GDK_DOUBLE_BUTTON_PRESS),
            (Press::Down, 3) => send(gdk::GDK_TRIPLE_BUTTON_PRESS),
            _ => {}
        }
    }

    fn key(&self, key: &KeyPress) {
        if !key.up
            && let Some(command) = key.commands.first()
        {
            let command = match command.as_str() {
                "selectAll" => "SelectAll",
                "copy" => "Copy",
                "cut" => "Cut",
                "paste" => "Paste",
                "undo" => "Undo",
                "redo" => "Redo",
                _ => return,
            };
            return self.view.execute_editing_command(command);
        }
        let value = key_value(key);
        self.event(if key.up { gdk::GDK_KEY_RELEASE } else { gdk::GDK_KEY_PRESS }, |event, _| {
            let (mut keys, mut count) = (std::ptr::null_mut(), 0);
            // SAFETY: an event of this kind has these fields; the keymap's list is this call's to free.
            unsafe {
                let event = &mut (*event).key;
                (event.keyval, event.state) = (value, held(key));
                let keymap = gdk::gdk_keymap_get_for_display(gdk::gdk_display_get_default());
                if gdk::gdk_keymap_get_entries_for_keyval(keymap, value, &mut keys, &mut count) != 0 && count > 0 {
                    event.hardware_keycode = (*keys).keycode as u16;
                    event.group = (*keys).group as u8;
                }
                glib::ffi::g_free(keys.cast());
            }
        });
    }

    fn insert(&self, text: &str) {
        self.view.execute_editing_command_with_argument("InsertText", text);
    }

    fn clear_cookies(&self, answer: Answer<()>) {
        self.clear(WebsiteDataTypes::COOKIES, answer);
    }

    fn clear_cache(&self, answer: Answer<()>) {
        self.clear(WebsiteDataTypes::DISK_CACHE | WebsiteDataTypes::MEMORY_CACHE, answer);
    }

    fn follow_requests(&self) {
        let (engine, next) = (self.engine.clone(), Cell::new(0_u64));
        self.view.connect_resource_load_started(move |_, resource, request| {
            let id = next.get().to_string();
            next.set(next.get() + 1);
            let tell = {
                let engine = engine.clone();
                move |method: &str, params: Value| {
                    if let Some(engine) = engine.upgrade() {
                        engine.protocol(method, params);
                    }
                }
            };
            let method = request.http_method().map_or_else(|| "GET".into(), String::from);
            tell("Network.requestWillBeSent", json!({ "requestId": id, "request": { "url": request.uri().map(String::from), "method": method } }));
            let (answered, of) = (tell.clone(), id.clone());
            resource.connect_response_notify(move |resource| {
                let Some(status) = resource.response().map(|response| response.status_code()).filter(|status| *status != 0) else { return };
                answered("Network.responseReceived", json!({ "requestId": of, "response": { "status": status } }));
                if status >= 400 {
                    let text = format!("Failed to load resource: the server responded with a status of {status} ()");
                    answered("Log.entryAdded", json!({ "entry": { "level": "error", "source": "network", "text": text } }));
                }
            });
            resource.connect_failed(move |_, error| tell("Network.loadingFailed", json!({ "requestId": id, "errorText": reason(error), "canceled": is_cancelled(error) })));
        });
    }

    fn dialog(&self, _: Kind, _: &str, _: &str, answer: DialogAnswer) {
        // WebKit shows the ones nobody waits for itself (`Watched::asked`).
        answer(false, None);
    }

    fn files(&self, multiple: bool, directories: bool, answer: FilesAnswer) {
        let action = if directories { gtk::FileChooserAction::SelectFolder } else { gtk::FileChooserAction::Open };
        let chooser = gtk::FileChooserNative::new(None, gtk::Window::NONE, action, None, None);
        chooser.set_select_multiple(multiple);
        let (answer, open) = (Cell::new(Some(answer)), self.chooser.clone());
        chooser.connect_response(move |chooser, response| {
            if let Some(answer) = answer.take() {
                answer((response == gtk::ResponseType::Accept).then(|| chooser.filenames()));
            }
            open.take();
        });
        chooser.show();
        self.chooser.replace(Some(chooser));
    }
}

impl Drop for Linux {
    fn drop(&mut self) {
        self.view.stop_loading();
        if let Some((context, id)) = self.downloads.take() {
            context.disconnect(id);
        }
        let Some(scripts) = self.scripts() else { return };
        for (world, name) in self.names.take() {
            if world.is_empty() {
                scripts.unregister_script_message_handler(name);
            } else {
                scripts.unregister_script_message_handler_in_world(name, &world);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_the_one_gdk_names() {
        let key = |key: &str, code: u32, shift: bool| key_value(&KeyPress { key: key.into(), code, shift, ..Default::default() });
        assert_eq!((key("Enter", 13, false), key("Tab", 9, true), key("F5", 116, false)), (0xff0d, 0xfe20, 0xffc2));
        // "t" has F5's code in lower case, "ł" none at all.
        assert_eq!((key("t", 84, false), key("ł", 0, false), key(" ", 32, false)), (0x74, 0x0100_0142, 0x20));
    }

    #[test]
    fn a_part_of_a_picture_is_cut_in_the_screens_pixels() {
        // Two by two points at two pixels each, the right half red.
        let red = |x: usize| if x >= 2 { 0xffff_0000_u32 } else { 0xff00_0000 };
        let data: Vec<u8> = (0..16).flat_map(|at| red(at % 4).to_ne_bytes()).collect();
        let clip = Clip { x: 1., y: 0., width: 1., height: 1., scale: 0.5 };
        let part = image::load_from_memory(&png(4, 4, 16, &data, 2., Some(clip)).unwrap()).unwrap().to_rgb8();
        assert_eq!((part.dimensions(), part.get_pixel(0, 0).0), ((1, 1), [255, 0, 0]));
    }
}
