//! WebView2, which speaks the DevTools protocol itself: calls and events pass as they are. Its own interface says what
//! the protocol does not: refused addresses, new windows, downloads, permissions, dialogs, sound and lost pages.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ade_host::shell::Url;
use ade_host::view::{Cookie, Frame, Heard, Listener, SameSite};
use gpui_kit::AsyncApp;
use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, ContentLoadingEventHandler, CreateCoreWebView2ControllerCompletedHandler, DevToolsProtocolEventReceivedEventHandler, DocumentTitleChangedEventHandler,
    DownloadStartingEventHandler, HistoryChangedEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler, NewWindowRequestedEventHandler, PermissionRequestedEventHandler,
    ProcessFailedEventHandler, ScriptDialogOpeningEventHandler, SourceChangedEventHandler, take_pwstr,
};
use windows::Win32::UI::WindowsAndMessaging::HWND_MESSAGE;
use windows::core::{BOOL, HSTRING, Interface as _, PWSTR};
use wry::{WebContext, WebViewBuilder, WebViewBuilderExtWindows as _, WebViewExtWindows as _};

type Allows = Arc<dyn Fn(&Url) -> bool + Send + Sync>;
type Reply = async_channel::Sender<Result<Value, String>>;

/// The events of the protocol the host listens for, once it turned their domain on.
const EVENTS: [&str; 15] = [
    "Page.frameNavigated",
    "Page.fileChooserOpened",
    "Page.javascriptDialogOpening",
    "Page.javascriptDialogClosed",
    "Runtime.bindingCalled",
    "Runtime.consoleAPICalled",
    "Runtime.exceptionThrown",
    "Network.requestWillBeSent",
    "Network.responseReceived",
    "Network.loadingFailed",
    "Log.entryAdded",
    "Overlay.inspectNodeRequested",
    "Overlay.inspectModeCanceled",
    "Input.dragIntercepted",
    "Inspector.targetCrashed",
];

/// What the page's place in the window is told. WebView2 lays an emulated size out itself.
#[derive(Clone, Copy)]
pub struct Metrics {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

/// What of a call belongs to whoever holds the web view: nothing here, WebView2 does it all.
#[expect(dead_code, reason = "WebKit's engines say these")]
pub enum Outside {
    Metrics(Option<Metrics>),
    Scheme(Option<bool>),
}

/// The folder WebView2 keeps a page's data in. Beside the program, where it goes by itself, it may not write.
fn folder(profile: Option<&Path>) -> PathBuf {
    profile.map_or_else(|| std::env::temp_dir().join("agent-private-pages"), |profile| profile.join("webview2"))
}

pub fn builder<'a>(profile: Option<&Path>) -> Result<WebViewBuilder<'a>, String> {
    // The view borrows the context, which is a path and little else, for as long as it lives.
    let context = Box::leak(Box::new(WebContext::new(Some(folder(profile)))));
    Ok(WebViewBuilder::new_with_web_context(context).with_incognito(profile.is_none()).with_browser_accelerator_keys(false).with_focused(false))
}

thread_local! {
    /// A view out of sight for each profile that had a page: WebView2 drops the session cookies with a profile's last view.
    static KEPT: RefCell<HashMap<PathBuf, Option<ICoreWebView2Controller>>> = RefCell::default();
}

/// Keeps `profile`, which `view` is in, until the app quits or forgets it.
pub fn keep(profile: &Path, view: &wry::WebView) {
    let profile = profile.to_path_buf();
    if KEPT.with_borrow(|kept| kept.contains_key(&profile)) {
        return;
    }
    KEPT.with_borrow_mut(|kept| kept.insert(profile.clone(), None));
    let made = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |_, controller| {
        KEPT.with_borrow_mut(|kept| {
            if let Some(held) = kept.get_mut(&profile) {
                *held = controller;
            }
        });
        Ok(())
    }));
    // SAFETY: on the main thread, which the views belong to.
    said(unsafe { view.environment().CreateCoreWebView2Controller(HWND_MESSAGE, &made) });
}

/// Deletes the data of a profile no page is open in. Its processes hold the files a while longer.
pub fn forget(profile: &Path) {
    if let Some(held) = KEPT.with_borrow_mut(|kept| kept.remove(profile)).flatten() {
        // SAFETY: as in `keep`.
        said(unsafe { held.Close() });
    }
    let folder = folder(Some(profile));
    std::thread::spawn(move || {
        for _ in 0..20 {
            match std::fs::remove_dir_all(&folder) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => std::thread::sleep(std::time::Duration::from_millis(500)),
                _ => return,
            }
        }
        eprintln!("ade: a removed browser profile's data is still there");
    });
}

struct Dialog {
    asked: ICoreWebView2ScriptDialogOpeningEventArgs,
    waits: ICoreWebView2Deferral,
}

pub struct Engine {
    view: ICoreWebView2,
    allows: Allows,
    heard: Listener,
    /// Where the load under way goes.
    going: RefCell<String>,
    loading: Cell<bool>,
    /// The load under way became a download.
    offered: Cell<bool>,
    dialog: RefCell<Option<Dialog>>,
    _receivers: RefCell<Vec<ICoreWebView2DevToolsProtocolEventReceiver>>,
}

/// A text WebView2 gives by a pointer it leaves to the caller.
fn text(read: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut text = PWSTR::null();
    read(&mut text).map(|()| take_pwstr(text)).unwrap_or_default()
}

fn flag(read: impl FnOnce(*mut BOOL) -> windows::core::Result<()>) -> bool {
    let mut flag = BOOL::default();
    read(&mut flag).is_ok() && flag.as_bool()
}

pub fn engine(view: &wry::WebView, allows: Allows, heard: Listener, _: AsyncApp, _: impl Fn(Outside) + 'static) -> Result<Rc<Engine>, String> {
    let engine = Rc::new(Engine {
        view: view.webview(),
        allows,
        heard,
        going: RefCell::default(),
        loading: Cell::new(false),
        offered: Cell::new(false),
        dialog: RefCell::default(),
        _receivers: RefCell::default(),
    });
    engine.follow().map_err(|error| error.message())?;
    // Chromium runs the scripts for new documents, which report the page's keys and sound, only with this domain on.
    engine.protocol("Page.enable", &json!({}), |_| {});
    Ok(engine)
}

impl Engine {
    fn hear(&self, heard: Heard) {
        (self.heard)(heard);
    }

    fn address(&self) -> Option<Url> {
        // SAFETY: on the view's thread, as every call here is.
        Url::parse(&text(|out| unsafe { self.view.Source(out) })).ok()
    }

    /// Listens to the view for as long as it lives: its handlers end with it.
    fn follow(self: &Rc<Self>) -> windows::core::Result<()> {
        let view = &self.view;
        let mut token = 0;
        /// A handler that does nothing once the engine is gone.
        macro_rules! on {
            ($handler:ident, |$engine:ident, $args:ident| $body:block) => {{
                let this: Weak<Engine> = Rc::downgrade(self);
                $handler::create(Box::new(move |_, args| {
                    if let (Some($engine), Some($args)) = (this.upgrade(), args) {
                        $body
                    }
                    Ok(())
                }))
            }};
        }
        // SAFETY: on the view's thread; the handlers are COM objects the view holds, and each out pointer lives for its call.
        unsafe {
            let settings = view.Settings()?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetIsBuiltInErrorPageEnabled(false)?;
            let starting = on!(NavigationStartingEventHandler, |engine, args| {
                let address = text(|out| args.Uri(out));
                let Ok(url) = Url::parse(&address) else { return args.SetCancel(true) };
                if !(engine.allows)(&url) {
                    args.SetCancel(true)?;
                    engine.hear(Heard::Blocked(url));
                } else {
                    *engine.going.borrow_mut() = address;
                    engine.offered.set(false);
                    engine.loading.set(true);
                    engine.hear(Heard::Frame(Frame::NavigationStarted { url }));
                    engine.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: true }));
                }
            });
            view.add_NavigationStarting(&starting, &mut token)?;
            let committed = on!(ContentLoadingEventHandler, |engine, args| {
                engine.let_go();
                if !flag(|out| args.IsErrorPage(out))
                    && let Some(url) = engine.address()
                {
                    engine.hear(Heard::Frame(Frame::DocumentCommitted { url }));
                }
            });
            view.add_ContentLoading(&committed, &mut token)?;
            let moved = on!(SourceChangedEventHandler, |engine, args| {
                if !flag(|out| args.IsNewDocument(out))
                    && let Some(url) = engine.address()
                {
                    engine.hear(Heard::Frame(Frame::AddressChanged { url }));
                }
            });
            view.add_SourceChanged(&moved, &mut token)?;
            let completed = on!(NavigationCompletedEventHandler, |engine, args| {
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                args.WebErrorStatus(&mut status)?;
                engine.loading.set(false);
                let left = status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED || engine.offered.replace(false);
                if !flag(|out| args.IsSuccess(out))
                    && !left
                    && let Ok(url) = Url::parse(&engine.going.borrow())
                {
                    engine.hear(Heard::Frame(Frame::NavigationFailed { url }));
                }
                engine.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: false }));
            });
            view.add_NavigationCompleted(&completed, &mut token)?;
            // Where the page can go changed, maybe without a load.
            let history = on!(HistoryChangedEventHandler, |engine, _args| {
                engine.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: engine.loading.get() }));
            });
            view.add_HistoryChanged(&history, &mut token)?;
            let titled = {
                let this = Rc::downgrade(self);
                DocumentTitleChangedEventHandler::create(Box::new(move |view, _| {
                    if let (Some(engine), Some(view)) = (this.upgrade(), view) {
                        engine.hear(Heard::Title(text(|out| view.DocumentTitle(out))));
                    }
                    Ok(())
                }))
            };
            view.add_DocumentTitleChanged(&titled, &mut token)?;
            let popup = on!(NewWindowRequestedEventHandler, |engine, args| {
                args.SetHandled(true)?;
                if let Ok(url) = Url::parse(&text(|out| args.Uri(out))) {
                    engine.hear(Heard::Popup(url));
                }
            });
            view.add_NewWindowRequested(&popup, &mut token)?;
            let refused = PermissionRequestedEventHandler::create(Box::new(|_, args| args.map_or(Ok(()), |args| args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY))));
            view.add_PermissionRequested(&refused, &mut token)?;
            let offered = on!(DownloadStartingEventHandler, |engine, args| {
                args.SetHandled(true)?;
                args.SetCancel(true)?;
                engine.offered.set(true);
                let download = args.DownloadOperation()?;
                if let Ok(url) = Url::parse(&text(|out| download.Uri(out))) {
                    engine.hear(Heard::Download(url));
                }
            });
            view.cast::<ICoreWebView2_4>()?.add_DownloadStarting(&offered, &mut token)?;
            let lost = on!(ProcessFailedEventHandler, |engine, args| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                args.ProcessFailedKind(&mut kind)?;
                if [COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED].contains(&kind) {
                    engine.let_go();
                    engine.hear(Heard::Frame(Frame::RendererTerminated));
                }
            });
            view.add_ProcessFailed(&lost, &mut token)?;
            // Comes only once the view's own dialogs are off (`quiet_dialogs`).
            let asked = on!(ScriptDialogOpeningEventHandler, |engine, args| {
                let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND::default();
                args.Kind(&mut kind)?;
                let kind = match kind {
                    COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => "confirm",
                    COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => "prompt",
                    COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => "beforeunload",
                    _ => "alert",
                };
                let params = json!({ "type": kind, "message": text(|out| args.Message(out)), "defaultPrompt": text(|out| args.DefaultText(out)) });
                engine.let_go();
                *engine.dialog.borrow_mut() = Some(Dialog { waits: args.GetDeferral()?, asked: args });
                engine.hear(Heard::Protocol { method: "Page.javascriptDialogOpening".into(), params });
            });
            view.add_ScriptDialogOpening(&asked, &mut token)?;
            for name in EVENTS {
                let receiver = view.GetDevToolsProtocolEventReceiver(&HSTRING::from(name))?;
                let said = on!(DevToolsProtocolEventReceivedEventHandler, |engine, args| {
                    let params = serde_json::from_str(&text(|out| args.ParameterObjectAsJson(out))).unwrap_or_default();
                    // A dialog of ours is told of already.
                    if !(name.starts_with("Page.javascriptDialog") && engine.dialog.borrow().is_some()) {
                        engine.hear(Heard::Protocol { method: name.into(), params });
                    }
                });
                receiver.add_DevToolsProtocolEventReceived(&said, &mut token)?;
                self._receivers.borrow_mut().push(receiver);
            }
        }
        Ok(())
    }

    pub fn load(&self, url: &Url) {
        // SAFETY: on the view's thread, as every call below.
        said(unsafe { self.view.Navigate(&HSTRING::from(url.as_str())) });
    }

    pub fn back(&self) {
        said(unsafe { self.view.GoBack() });
    }

    pub fn forward(&self) {
        said(unsafe { self.view.GoForward() });
    }

    pub fn reload(&self) {
        said(unsafe { self.view.Reload() });
    }

    /// Turns the page's sound off or on, and says what it then is.
    pub fn mute(&self, muted: bool) -> Result<bool, String> {
        let view = self.view.cast::<ICoreWebView2_8>().map_err(|_| "This version of WebView2 cannot mute a page.".to_string())?;
        unsafe { view.SetIsMuted(muted) }.map_err(|error| error.message())?;
        Ok(flag(|out| unsafe { view.IsMuted(out) }))
    }

    pub fn inspect(&self) {
        said(unsafe { self.view.OpenDevToolsWindow() });
    }

    /// The view takes this with its next document; until then its own dialogs show, and the protocol answers them.
    pub fn quiet_dialogs(&self) {
        said(unsafe { self.view.Settings().and_then(|settings| settings.SetAreDefaultScriptDialogsEnabled(false)) });
    }

    /// Ends the dialog that waits: the page went away, or the view closes.
    pub fn let_go(&self) {
        self.answer_dialog(false, "");
    }

    /// Whether there was one.
    fn answer_dialog(&self, accept: bool, text: &str) -> bool {
        let Some(Dialog { asked, waits }) = self.dialog.take() else { return false };
        if accept {
            said(unsafe { asked.SetResultText(&HSTRING::from(text)) });
            said(unsafe { asked.Accept() });
        }
        said(unsafe { waits.Complete() });
        self.hear(Heard::Protocol { method: "Page.javascriptDialogClosed".into(), params: json!({ "result": accept }) });
        true
    }

    /// Puts the cookies in the page's profile and answers with the hosts of those it refused.
    pub fn store_cookies(&self, cookies: Vec<Cookie>, answer: async_channel::Sender<Result<Vec<String>, String>>) {
        let left = Rc::new(Cell::new(cookies.len()));
        let refused = Rc::new(RefCell::new(Vec::new()));
        if cookies.is_empty() {
            drop(answer.try_send(Ok(Vec::new())));
            return;
        }
        for cookie in cookies {
            let (left, refused, answer, params) = (left.clone(), refused.clone(), answer.clone(), kept(&cookie));
            self.protocol("Network.setCookie", &params, move |result| {
                if !result.is_ok_and(|result| result["success"] == true) {
                    refused.borrow_mut().push(cookie.host);
                }
                left.set(left.get() - 1);
                if left.get() == 0 {
                    drop(answer.try_send(Ok(refused.take())));
                }
            });
        }
    }

    #[cfg(feature = "driver")]
    pub fn thumb(&self, back: bool, x: f64, y: f64) {
        press(&self.view, if back { "back" } else { "forward" }, x, y);
    }

    #[cfg(feature = "driver")]
    pub fn crash(&self) {
        self.protocol("Page.crash", &json!({}), |_| {});
    }

    pub fn call(&self, method: &str, params: &Value, reply: Reply) {
        if method == "Page.handleJavaScriptDialog" && self.answer_dialog(params["accept"] == true, params["promptText"].as_str().unwrap_or_default()) {
            return drop(reply.try_send(Ok(json!({}))));
        }
        self.protocol(method, params, move |result| drop(reply.try_send(result)));
    }

    fn protocol(&self, method: &str, params: &Value, answer: impl FnOnce(Result<Value, String>) + 'static) {
        protocol(&self.view, method, params, answer);
    }
}

fn protocol(view: &ICoreWebView2, method: &str, params: &Value, answer: impl FnOnce(Result<Value, String>) + 'static) {
    let answer = Rc::new(Cell::new(Some(answer)));
    let late = answer.clone();
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, said| {
        let said: Value = serde_json::from_str(&said).unwrap_or_default();
        let result = result.map(|()| said.clone()).map_err(|error| said["message"].as_str().map_or_else(|| error.message(), String::from));
        if let Some(answer) = answer.take() {
            answer(result);
        }
        Ok(())
    }));
    // SAFETY: a call on the main thread, which owns the view.
    if let Err(error) = unsafe { view.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params.to_string()), &done) }
        && let Some(answer) = late.take()
    {
        answer(Err(error.message()));
    }
}

#[cfg(feature = "driver")]
fn press(view: &ICoreWebView2, button: &str, x: f64, y: f64) {
    for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
        let button = if kind == "mouseMoved" { "none" } else { button };
        protocol(view, "Input.dispatchMouseEvent", &json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": 1 }), |_| {});
    }
}

/// Whether a DevTools window inspects the page at `address`: only its title says so.
#[cfg(feature = "driver")]
pub fn inspected(address: &str) -> bool {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW};
    unsafe extern "system" fn read(window: HWND, titles: LPARAM) -> BOOL {
        let mut title = [0; 512];
        // SAFETY: `titles` is the vector below, which outlives the call.
        unsafe {
            let length = GetWindowTextW(window, &mut title) as usize;
            (*(titles.0 as *mut Vec<String>)).push(String::from_utf16_lossy(&title[..length]));
        }
        true.into()
    }
    let mut titles: Vec<String> = Vec::new();
    // SAFETY: the callback runs only during the call.
    let _ = unsafe { EnumWindows(Some(read), LPARAM(&raw mut titles as isize)) };
    let page = address.split_once("://").map_or(address, |(_, page)| page).trim_end_matches('/');
    titles.iter().any(|title| title.starts_with("DevTools") && title.contains(page))
}

#[cfg(feature = "driver")]
pub fn click(view: &wry::WebView, x: f64, y: f64) {
    press(&view.webview(), "left", x, y);
}

#[cfg(feature = "driver")]
pub fn wheel(view: &wry::WebView, x: f64, y: f64, by: i32) {
    protocol(&view.webview(), "Input.dispatchMouseEvent", &json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": by }), |_| {});
}

/// A cookie as `Network.setCookie` takes it.
fn kept(cookie: &Cookie) -> Value {
    let mut params = json!({ "url": cookie.url, "name": cookie.name, "value": cookie.value, "path": cookie.path, "secure": cookie.secure, "httpOnly": cookie.http_only });
    if let Some(domain) = &cookie.domain {
        params["domain"] = json!(domain);
    }
    if let Some(expires) = cookie.expires {
        params["expires"] = json!(expires);
    }
    let same_site = match cookie.same_site {
        SameSite::Unspecified => return params,
        SameSite::None => "None",
        SameSite::Lax => "Lax",
        SameSite::Strict => "Strict",
    };
    params["sameSite"] = json!(same_site);
    params
}

fn said(result: windows::core::Result<()>) {
    if let Err(error) = result {
        eprintln!("ade: a web page's view: {}", error.message());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cookie_of_one_host_names_no_domain() {
        let mut cookie = Cookie {
            url: "https://example.com/".into(),
            host: "example.com".into(),
            domain: None,
            name: "a".into(),
            value: "b".into(),
            path: "/".into(),
            secure: true,
            http_only: false,
            same_site: SameSite::Unspecified,
            expires: None,
        };
        assert_eq!(kept(&cookie), json!({ "url": "https://example.com/", "name": "a", "value": "b", "path": "/", "secure": true, "httpOnly": false }));
        (cookie.domain, cookie.same_site, cookie.expires) = (Some(".example.com".into()), SameSite::Lax, Some(9));
        let kept = kept(&cookie);
        assert_eq!((&kept["domain"], &kept["sameSite"], &kept["expires"]), (&json!(".example.com"), &json!("Lax"), &json!(9)));
    }
}
