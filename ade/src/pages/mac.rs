//! WKWebView as `Webkit` drives it. wry makes the view; its delegates are replaced by one that says all the host asks
//! about: refused addresses, downloads, dialogs, files, and with WebKit's own private calls sound and requests.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{NonNull, null_mut};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ade_host::shell::{Url, task};
use ade_host::view::{Cookie, Frame, Heard, Listener, SameSite};
use block2::{DynBlock, RcBlock};
use gpui_kit::AsyncApp;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, ProtocolObject};
use objc2::{AllocAnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSBitmapImageFileType, NSBitmapImageRep, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSImage, NSModalResponse, NSModalResponseOK, NSOpenPanel,
    NSTextField,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSDate, NSDictionary, NSError, NSHTTPCookie, NSHTTPURLResponse, NSJSONSerialization, NSJSONWritingOptions, NSKeyValueObservingOptions, NSNotFound, NSNumber,
    NSObjectNSKeyValueObserverRegistration as _, NSObjectProtocol, NSPoint, NSProcessInfo, NSRange, NSRect, NSSet, NSSize, NSString, NSURL, NSURLRequest, NSURLResponse, NSUUID, ns_string,
};
use objc2_web_kit::{
    WKContentWorld, WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy,
    WKOpenPanelParameters, WKPermissionDecision, WKScriptMessage, WKScriptMessageHandler, WKSecurityOrigin, WKSnapshotConfiguration, WKUIDelegate, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};
use serde_json::{Value, json};
use wry::{WebViewBuilder, WebViewBuilderExtDarwin as _, WebViewExtMacOS as _};

use super::webkit::{Answer, Button, Clip, DialogAnswer, Failed, FilesAnswer, KeyPress, Kind, Native, Outside, Pointer, Press, Webkit};

type Allows = Arc<dyn Fn(&Url) -> bool + Send + Sync>;

/// What the delegate watches of the view.
const WATCHED: [&str; 5] = ["title", "URL", "loading", "canGoBack", "canGoForward"];

fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("pages run on the main thread")
}

/// The store a profile's folder stands for: WebKit names its stores itself, by an id.
fn store_id(profile: &std::path::Path) -> [u8; 16] {
    // FNV-1a over the path with each of two seeds: it has to be the same in every version of the app.
    let hash = |seed: u64| profile.as_os_str().as_encoded_bytes().iter().fold(seed, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3));
    let mut id = [0; 16];
    id[..8].copy_from_slice(&hash(0xcbf2_9ce4_8422_2325).to_be_bytes());
    id[8..].copy_from_slice(&hash(0x6c62_272e_07bb_0142).to_be_bytes());
    // The bits that make it a random UUID, which WebKit asks for.
    id[6] = id[6] & 0x0f | 0x40;
    id[8] = id[8] & 0x3f | 0x80;
    id
}

/// Safari's own words: some sites refuse a browser they do not know.
fn user_agent() -> String {
    let version = NSProcessInfo::processInfo().operatingSystemVersion().majorVersion;
    let safari = if version >= 26 { version } else { version + 3 };
    format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{safari}.0 Safari/605.1.15")
}

thread_local! {
    /// The cookies of a session last as long as its store, and WebKit drops that with the profile's last page.
    static STORES: RefCell<HashMap<[u8; 16], Retained<WKWebsiteDataStore>>> = RefCell::default();
    static SAVES: Cell<bool> = const { Cell::new(false) };
}

/// Writes a store's cookies to the disk now: WebKit does it a while after they came, and an app that quits before that
/// loses them.
fn save_cookies(store: &WKWebsiteDataStore) {
    // SAFETY: on the main thread, with a handler WebKit copies.
    unsafe {
        let cookies = store.httpCookieStore();
        if cookies.respondsToSelector(sel!(_flushCookiesToDiskWithCompletionHandler:)) {
            let done = RcBlock::new(|| {});
            let _: () = msg_send![&*cookies, _flushCookiesToDiskWithCompletionHandler: &*done];
        }
    }
}

pub fn builder<'a>(profile: Option<&std::path::Path>) -> Result<WebViewBuilder<'a>, String> {
    if let Some(profile) = profile {
        let id = store_id(profile);
        // SAFETY: on the main thread.
        let store = unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&NSUUID::from_bytes(id), main_thread()) };
        STORES.with_borrow_mut(|stores| {
            stores.entry(id).or_insert(store);
        });
    }
    let builder = WebViewBuilder::new().with_user_agent(user_agent()).with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled).with_focused(false);
    Ok(match profile {
        Some(profile) => builder.with_data_store_identifier(store_id(profile)),
        None => builder.with_incognito(true),
    })
}

pub fn engine(view: &wry::WebView, allows: Allows, heard: Listener, cx: AsyncApp, outside: impl Fn(Outside) + 'static) -> Result<Rc<Webkit>, String> {
    if !SAVES.replace(true) {
        // The app is busy opening the page.
        cx.spawn(async move |cx| {
            cx.update(|cx| {
                let save = |_: &mut gpui_kit::App| {
                    STORES.with_borrow(|stores| stores.values().for_each(|store| save_cookies(store)));
                    async {}
                };
                cx.on_app_quit(save).detach();
            });
        })
        .detach();
    }
    Ok(Webkit::new(heard, cx, outside, |engine| Box::new(Mac::new(view, allows, engine))))
}

pub fn forget(profile: &std::path::Path) {
    // The store's class sets WebKit up only with a store of its own, and the app forgets as it starts, before any page.
    // SAFETY: on the main thread.
    drop(unsafe { WKWebsiteDataStore::nonPersistentDataStore(main_thread()) });
    let done = RcBlock::new(|error: *mut NSError| {
        // SAFETY: WebKit passes an error or null.
        if let Some(error) = unsafe { error.as_ref() } {
            eprintln!("ade: a removed browser profile's data is still there: {}", error.localizedDescription());
        }
    });
    // SAFETY: on the main thread, with a handler WebKit copies.
    unsafe { WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&NSUUID::from_bytes(store_id(profile)), &done, main_thread()) };
}

struct Watched {
    engine: Weak<Webkit>,
    view: objc2::rc::Weak<WKWebView>,
    allows: Allows,
    /// A main-frame load that has not committed.
    under_way: Cell<bool>,
    /// The page's last address that was let through.
    let_through: RefCell<Option<Url>>,
    committed: RefCell<String>,
    title: RefCell<String>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Watched]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_action(&self, _view: &WKWebView, action: &WKNavigationAction, decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
            // SAFETY: on the main thread, with the action WebKit asks about.
            let allowed = unsafe { self.allows(action) };
            decide.call((if allowed { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(&self, _view: &WKWebView, response: &WKNavigationResponse, decide: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) {
            // SAFETY: on the main thread, with the response WebKit asks about.
            let (shown, answer) = unsafe { (response.canShowMIMEType(), response.response()) };
            let attached = answer.downcast_ref::<NSHTTPURLResponse>().and_then(|answer| answer.valueForHTTPHeaderField(ns_string!("Content-Disposition")));
            let offered = !shown || attached.is_some_and(|attached| attached.to_string().trim_start().to_ascii_lowercase().starts_with("attachment"));
            if offered && let Some(url) = answer.URL().and_then(|url| parsed(&url)) {
                self.hear(Heard::Download(url));
            }
            decide.call((if offered { WKNavigationResponsePolicy::Cancel } else { WKNavigationResponsePolicy::Allow },));
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.set_out(view);
        }

        #[unsafe(method(webView:didReceiveServerRedirectForProvisionalNavigation:))]
        fn redirected(&self, view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.set_out(view);
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.ivars().under_way.set(false);
            let (Some(url), Some(engine)) = (address(view), self.ivars().engine.upgrade()) else { return };
            // macOS 26 puts a blank page in the place of one at a port it refuses, without an error.
            if url.as_str() == "about:blank"
                && let Some(asked) = self.ivars().let_through.borrow().clone().filter(|asked| *asked != url)
            {
                return lost(&engine, Some(asked), "net::ERR_UNSAFE_PORT");
            }
            *self.ivars().committed.borrow_mut() = url.to_string();
            self.ivars().title.borrow_mut().clear();
            engine.committed(url.as_str());
            engine.hear(Heard::Frame(Frame::DocumentCommitted { url }));
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: false }));
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_early(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            self.ivars().under_way.set(false);
            self.failed(error);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed_late(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            self.failed(error);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn terminated(&self, _view: &WKWebView) {
            self.ivars().under_way.set(false);
            if let Some(engine) = self.ivars().engine.upgrade() {
                engine.let_go();
                engine.protocol("Inspector.targetCrashed", json!({}));
                engine.hear(Heard::Frame(Frame::RendererTerminated));
            }
        }
    }

    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn new_window(&self, _view: &WKWebView, _with: &WKWebViewConfiguration, action: &WKNavigationAction, _features: &WKWindowFeatures) -> Option<Retained<WKWebView>> {
            // SAFETY: on the main thread, with the action WebKit asks about.
            if let Some(url) = unsafe { action.request() }.URL().and_then(|url| parsed(&url)) {
                self.hear(Heard::Popup(url));
            }
            None
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(&self, _view: &WKWebView, message: &NSString, _frame: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
            let done = done.copy();
            self.asked(Kind::Alert, message, None, Box::new(move |_, _| done.call(())));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(&self, _view: &WKWebView, message: &NSString, _frame: &WKFrameInfo, done: &DynBlock<dyn Fn(Bool)>) {
            let done = done.copy();
            self.asked(Kind::Confirm, message, None, Box::new(move |accepted, _| done.call((Bool::new(accepted),))));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompt(&self, _view: &WKWebView, message: &NSString, default: Option<&NSString>, _frame: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSString)>) {
            let done = done.copy();
            let answer = move |accepted: bool, text: Option<String>| {
                let text = accepted.then(|| NSString::from_str(&text.unwrap_or_default()));
                done.call((text.as_deref().map_or(null_mut(), |text| std::ptr::from_ref(text).cast_mut()),));
            };
            self.asked(Kind::Prompt, message, default, Box::new(answer));
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn open_panel(&self, _view: &WKWebView, asked: &WKOpenPanelParameters, _frame: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>) {
            let done = done.copy();
            let answer: FilesAnswer = Box::new(move |files| {
                let files = files.map(|files| {
                    let files: Vec<_> = files.iter().filter_map(|file| file.to_str()).map(|file| NSURL::fileURLWithPath(&NSString::from_str(file))).collect();
                    NSArray::from_retained_slice(&files)
                });
                done.call((files.as_deref().map_or(null_mut(), |files| std::ptr::from_ref(files).cast_mut()),));
            });
            let Some(engine) = self.ivars().engine.upgrade() else { return answer(None) };
            // SAFETY: on the main thread, with the parameters WebKit asks with.
            let (multiple, directories) = unsafe { (asked.allowsMultipleSelection(), asked.allowsDirectories()) };
            engine.chooses(multiple, directories, answer);
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn capture(&self, _view: &WKWebView, _origin: &WKSecurityOrigin, _frame: &WKFrameInfo, _kind: WKMediaCaptureType, decide: &DynBlock<dyn Fn(WKPermissionDecision)>) {
            decide.call((WKPermissionDecision::Deny,));
        }
    }

    unsafe impl WKScriptMessageHandler for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn told(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: on the main thread, with the message WebKit hands over.
            let (world, name, body) = unsafe { (message.world().name(), message.name(), message.body()) };
            let (Some(engine), Ok(body)) = (self.ivars().engine.upgrade(), body.downcast::<NSString>()) else { return };
            engine.told(&world.map(|world| world.to_string()).unwrap_or_default(), &name.to_string(), &body.to_string());
        }
    }

    impl Delegate {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observed(&self, key: Option<&NSString>, _object: Option<&AnyObject>, _change: Option<&NSDictionary<NSString, AnyObject>>, _context: *mut c_void) {
            let (Some(key), Some(view)) = (key, self.ivars().view.load()) else { return };
            self.changed(&key.to_string(), &view);
        }

        // WebKit's own: a page asks before it is left.
        #[unsafe(method(_webView:runBeforeUnloadConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn before_unload(&self, _view: &WKWebView, message: &NSString, _frame: &WKFrameInfo, done: &DynBlock<dyn Fn(Bool)>) {
            let done = done.copy();
            self.asked(Kind::BeforeUnload, message, None, Box::new(move |accepted, _| done.call((Bool::new(accepted),))));
        }

        // `_WKResourceLoadDelegate`: each request of the page, as an agent hears of it.
        #[unsafe(method(webView:resourceLoad:didSendRequest:))]
        fn sent(&self, _view: &WKWebView, load: &AnyObject, request: &NSURLRequest) {
            let (Some(engine), Some(url)) = (self.ivars().engine.upgrade(), request.URL().and_then(|url| url.absoluteString())) else { return };
            let method = request.HTTPMethod().map_or_else(|| "GET".into(), |method| method.to_string());
            engine.protocol("Network.requestWillBeSent", json!({ "requestId": load_id(load), "request": { "url": url.to_string(), "method": method } }));
        }

        #[unsafe(method(webView:resourceLoad:didReceiveResponse:))]
        fn received(&self, _view: &WKWebView, load: &AnyObject, response: &NSURLResponse) {
            let Some(engine) = self.ivars().engine.upgrade() else { return };
            let Some(status) = response.downcast_ref::<NSHTTPURLResponse>().map(|response| response.statusCode()) else { return };
            engine.protocol("Network.responseReceived", json!({ "requestId": load_id(load), "response": { "status": status } }));
            if status >= 400 {
                let text = format!("Failed to load resource: the server responded with a status of {status} ({})", NSHTTPURLResponse::localizedStringForStatusCode(status));
                engine.protocol("Log.entryAdded", json!({ "entry": { "level": "error", "source": "network", "text": text } }));
            }
        }

        #[unsafe(method(webView:resourceLoad:didCompleteWithError:response:))]
        fn completed(&self, _view: &WKWebView, load: &AnyObject, error: Option<&NSError>, _response: Option<&NSURLResponse>) {
            let (Some(engine), Some(error)) = (self.ivars().engine.upgrade(), error) else { return };
            engine.protocol("Network.loadingFailed", json!({ "requestId": load_id(load), "errorText": reason(error), "canceled": is_cancelled(error) }));
        }
    }
);

fn load_id(load: &AnyObject) -> String {
    // SAFETY: `_WKResourceLoadInfo` has this property, a uint64_t.
    let id: u64 = unsafe { msg_send![load, resourceLoadID] };
    id.to_string()
}

fn parsed(url: &NSURL) -> Option<Url> {
    Url::parse(&url.absoluteString()?.to_string()).ok()
}

fn address(view: &WKWebView) -> Option<Url> {
    // SAFETY: on the main thread.
    unsafe { view.URL() }.and_then(|url| parsed(&url))
}

/// A load another one replaced, one the user stopped, or one a delegate of ours refused.
/// Why a load failed, by the name every agent and developer knows from Chromium; WebKit's words, in the system's
/// language, for the rest.
fn reason(error: &NSError) -> String {
    let name = match error.code() {
        _ if error.domain().to_string() != "NSURLErrorDomain" => "",
        -1001 => "TIMED_OUT",
        -1003 | -1006 => "NAME_NOT_RESOLVED",
        -1004 => "CONNECTION_REFUSED",
        -1005 => "CONNECTION_CLOSED",
        -1007 => "TOO_MANY_REDIRECTS",
        -1009 => "INTERNET_DISCONNECTED",
        -1011 | -1017 => "INVALID_RESPONSE",
        -1200 => "SSL_PROTOCOL_ERROR",
        -1201 | -1204 => "CERT_DATE_INVALID",
        -1202 | -1203 => "CERT_AUTHORITY_INVALID",
        _ => "",
    };
    if name.is_empty() { error.localizedDescription().to_string() } else { format!("net::ERR_{name}") }
}

fn is_cancelled(error: &NSError) -> bool {
    let domain = error.domain().to_string();
    (domain == "NSURLErrorDomain" && error.code() == -999) || (domain == "WebKitErrorDomain" && error.code() == 102)
}

/// Says that the load of `url` failed.
fn lost(engine: &Webkit, url: Option<Url>, reason: &str) {
    engine.protocol("Network.loadingFailed", json!({ "requestId": "", "type": "Document", "errorText": reason }));
    if let Some(url) = url {
        engine.hear(Heard::Frame(Frame::NavigationFailed { url }));
    }
    engine.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: false }));
}

impl Delegate {
    fn hear(&self, heard: Heard) {
        if let Some(engine) = self.ivars().engine.upgrade() {
            engine.hear(heard);
        }
    }

    unsafe fn allows(&self, action: &WKNavigationAction) -> bool {
        // SAFETY: the caller's.
        let (target, request, downloads) = unsafe { (action.targetFrame(), action.request(), action.shouldPerformDownload()) };
        let Some(url) = request.URL().and_then(|url| parsed(&url)) else { return false };
        if downloads {
            self.hear(Heard::Download(url));
            return false;
        }
        // One without a frame goes on to `new_window`; a frame of the page is the page's own affair.
        // SAFETY: the caller's.
        if target.is_none_or(|frame| !unsafe { frame.isMainFrame() }) {
            return true;
        }
        if (self.ivars().allows)(&url) {
            *self.ivars().let_through.borrow_mut() = Some(url);
            return true;
        }
        self.hear(Heard::Blocked(url));
        false
    }

    fn set_out(&self, view: &WKWebView) {
        self.ivars().under_way.set(true);
        if let Some(url) = address(view) {
            self.hear(Heard::Frame(Frame::NavigationStarted { url }));
        }
    }

    fn failed(&self, error: &NSError) {
        let Some(engine) = self.ivars().engine.upgrade() else { return };
        if is_cancelled(error) {
            return engine.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: false }));
        }
        let failing = error.userInfo().objectForKey(ns_string!("NSErrorFailingURLKey")).and_then(|url| url.downcast::<NSURL>().ok());
        lost(&engine, failing.and_then(|url| parsed(&url)), &reason(error));
    }

    fn asked(&self, kind: Kind, message: &NSString, default: Option<&NSString>, answer: DialogAnswer) {
        match self.ivars().engine.upgrade() {
            Some(engine) => engine.asked(kind, &message.to_string(), &default.map(|text| text.to_string()).unwrap_or_default(), answer),
            None => answer(false, None),
        }
    }

    fn changed(&self, key: &str, view: &WKWebView) {
        // SAFETY: on the main thread.
        let loading = unsafe { view.isLoading() };
        match key {
            "title" => {
                // SAFETY: on the main thread.
                let title = unsafe { view.title() }.map(|title| title.to_string()).unwrap_or_default();
                if *self.ivars().title.borrow() != title {
                    *self.ivars().title.borrow_mut() = title.clone();
                    self.hear(Heard::Title(title));
                }
            }
            "URL" => {
                let Some(url) = address(view).filter(|_| !self.ivars().under_way.get()) else { return };
                let moved = {
                    let known = self.ivars().committed.borrow();
                    !known.is_empty() && *known != url.as_str()
                };
                // The first address of a load comes before the load says it began.
                if moved && !loading {
                    *self.ivars().committed.borrow_mut() = url.to_string();
                    self.hear(Heard::Frame(Frame::AddressChanged { url }));
                }
            }
            // WebKit takes this back before it says that the load failed: the failure says so itself, after what failed.
            _ if !loading && self.ivars().under_way.get() => {}
            "loading" => self.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: loading })),
            // Where the page can go changed without a load, as `pushState` does.
            _ if !loading => self.hear(Heard::Frame(Frame::LoadingStateChanged { is_loading: false })),
            _ => {}
        }
    }
}

/// Steps the page's history with a mouse's thumb buttons over it: WebKit gives a page them as the middle button.
fn thumbs(view: &Retained<WKWebView>) -> Option<Retained<AnyObject>> {
    let watched = objc2::rc::Weak::from_retained(view);
    let monitor = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: a local monitor gets events of the kinds it asked for, on the main thread.
        let pressed = unsafe { event.as_ref() };
        let back = pressed.buttonNumber() == 3;
        let Some(view) = watched.load().filter(|view| (back || pressed.buttonNumber() == 4) && lies_under(view, pressed)) else { return event.as_ptr() };
        if pressed.r#type() == NSEventType::OtherMouseUp {
            // SAFETY: on the main thread.
            unsafe { if back { view.goBack() } else { view.goForward() } };
        }
        null_mut()
    });
    // SAFETY: the block gives back the event it got or null; the monitor is taken off in `drop`.
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::OtherMouseDown | NSEventMask::OtherMouseUp, &monitor) }
}

/// Whether the event is at the page, with nothing of the app above it there.
fn lies_under(view: &WKWebView, event: &NSEvent) -> bool {
    let Some(window) = view.window().filter(|window| window.windowNumber() == event.windowNumber()) else { return false };
    let hit = window.contentView().and_then(|content| content.hitTest(event.locationInWindow()));
    hit.is_some_and(|hit| hit.isDescendantOf(view))
}

pub struct Mac {
    view: Retained<WKWebView>,
    thumbs: Option<Retained<AnyObject>>,
    delegate: Retained<Delegate>,
    /// The scripts and handlers of the view, by world and name.
    names: RefCell<Vec<(String, &'static str)>>,
}

impl Mac {
    pub fn new(webview: &wry::WebView, allows: Allows, engine: Weak<Webkit>) -> Mac {
        let mtm = main_thread();
        let view: Retained<WKWebView> = Retained::into_super(webview.webview());
        let watched = Watched {
            engine,
            view: objc2::rc::Weak::from_retained(&view),
            allows,
            under_way: Cell::new(false),
            let_through: RefCell::default(),
            committed: RefCell::default(),
            title: RefCell::default(),
        };
        let delegate = Delegate::alloc(mtm).set_ivars(watched);
        // SAFETY: NSObject's init on a new object; the delegates and observers are taken off in `drop`.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setAllowsBackForwardNavigationGestures(true);
            view.setAllowsMagnification(true);
            for key in WATCHED {
                view.addObserver_forKeyPath_options_context(&delegate, &NSString::from_str(key), NSKeyValueObservingOptions::New, null_mut());
            }
            // The inspector, which Safari's Develop menu and the page's own menu open too.
            let preferences = view.configuration().preferences();
            let _: () = msg_send![&*preferences, setValue: &*NSNumber::new_bool(true), forKey: ns_string!("developerExtrasEnabled")];
            if view.respondsToSelector(sel!(setInspectable:)) {
                view.setInspectable(true);
            }
        }
        Mac { thumbs: thumbs(&view), view, delegate, names: RefCell::default() }
    }

    fn world(name: &str) -> Retained<WKContentWorld> {
        // WebKit drops a named world, and all its scripts keep in the pages, with the last hold on it.
        thread_local!(static WORLDS: RefCell<HashMap<String, Retained<WKContentWorld>>> = RefCell::default());
        if name.is_empty() {
            // SAFETY: on the main thread.
            return unsafe { WKContentWorld::pageWorld(main_thread()) };
        }
        // SAFETY: on the main thread.
        WORLDS.with_borrow_mut(|worlds| worlds.entry(name.into()).or_insert_with(|| unsafe { WKContentWorld::worldWithName(&NSString::from_str(name), main_thread()) }).clone())
    }

    fn controller(&self) -> Retained<WKUserContentController> {
        // SAFETY: on the main thread.
        unsafe { self.view.configuration().userContentController() }
    }

    fn store(&self) -> Retained<WKWebsiteDataStore> {
        // SAFETY: on the main thread.
        unsafe { self.view.configuration().websiteDataStore() }
    }

    fn clear(&self, kinds: &[&str], answer: Answer<()>) {
        let kinds: Vec<_> = kinds.iter().map(|kind| NSString::from_str(kind)).collect();
        let done = once(move |()| answer(Ok(())));
        let done = RcBlock::new(move || done(()));
        // SAFETY: on the main thread, with a handler WebKit copies.
        unsafe { self.store().removeDataOfTypes_modifiedSince_completionHandler(&NSSet::from_retained_slice(&kinds), &NSDate::distantPast(), &done) };
    }

    /// The point of the window that `x` and `y` of the view are at.
    fn in_window(&self, x: f64, y: f64) -> NSPoint {
        let y = if self.view.isFlipped() { y } else { self.view.frame().size.height - y };
        self.view.convertPoint_toView(NSPoint::new(x, y), None)
    }

    fn window_number(&self) -> isize {
        self.view.window().map_or(0, |window| window.windowNumber())
    }
}

/// What makes a cookie the same one: its name, its host and its path.
fn named(cookie: &NSHTTPCookie) -> (String, String, String) {
    (cookie.name().to_string(), cookie.domain().to_string(), cookie.path().to_string())
}

fn made(cookie: Cookie) -> Option<Retained<NSHTTPCookie>> {
    use objc2_foundation::{
        NSHTTPCookieDomain, NSHTTPCookieExpires, NSHTTPCookieName, NSHTTPCookiePath, NSHTTPCookieSameSiteLax, NSHTTPCookieSameSitePolicy, NSHTTPCookieSameSiteStrict, NSHTTPCookieSecure,
        NSHTTPCookieValue,
    };
    let text = |text: &str| -> Retained<AnyObject> { Retained::into_super(Retained::into_super(NSString::from_str(text))) };
    let object = |object: Retained<NSObject>| -> Retained<AnyObject> { Retained::into_super(object) };
    // SAFETY: the keys are Foundation's constants, each with the value its documentation names.
    unsafe {
        let mut keys: Vec<&NSString> = vec![NSHTTPCookieName, NSHTTPCookieValue, NSHTTPCookieDomain, NSHTTPCookiePath];
        let mut values = vec![text(&cookie.name), text(&cookie.value), text(cookie.domain.as_deref().unwrap_or(&cookie.host)), text(&cookie.path)];
        if cookie.secure {
            keys.push(NSHTTPCookieSecure);
            values.push(text("TRUE"));
        }
        if cookie.http_only {
            keys.push(ns_string!("HttpOnly"));
            values.push(text("TRUE"));
        }
        if let Some(expires) = cookie.expires {
            keys.push(NSHTTPCookieExpires);
            values.push(object(Retained::into_super(NSDate::dateWithTimeIntervalSince1970(expires as f64))));
        }
        let same_site: Option<Retained<AnyObject>> = match cookie.same_site {
            SameSite::Lax => Some(text(&NSHTTPCookieSameSiteLax.to_string())),
            SameSite::Strict => Some(text(&NSHTTPCookieSameSiteStrict.to_string())),
            SameSite::Unspecified => None,
            SameSite::None => Some(text("none")),
        };
        if let Some(same_site) = same_site {
            keys.push(NSHTTPCookieSameSitePolicy);
            values.push(same_site);
        }
        NSHTTPCookie::cookieWithProperties(&NSDictionary::from_retained_objects(&keys, &values))
    }
}

/// A block may be called again, what it answers only once.
fn once<T>(run: impl FnOnce(T) + 'static) -> impl Fn(T) {
    let run = Cell::new(Some(run));
    move |value| {
        if let Some(run) = run.take() {
            run(value);
        }
    }
}

/// Why a script failed.
fn failure(error: &NSError) -> Failed {
    let said = error.userInfo().objectForKey(ns_string!("WKJavaScriptExceptionMessage")).and_then(|said| said.downcast::<NSString>().ok());
    match said {
        Some(said) => Failed::Script(said.to_string()),
        None => Failed::Other(error.localizedDescription().to_string()),
    }
}

fn json_of(value: &AnyObject) -> Result<Value, Failed> {
    let unread = || Failed::Other("Object couldn't be returned by value".into());
    let wrapped = NSArray::from_slice(&[value]);
    // SAFETY: a JSON object by the check before it is written.
    unsafe {
        if !NSJSONSerialization::isValidJSONObject(&wrapped) {
            return Err(unread());
        }
        let data = NSJSONSerialization::dataWithJSONObject_options_error(&wrapped, NSJSONWritingOptions::empty()).map_err(|_| unread())?;
        serde_json::from_slice::<Vec<Value>>(&data.to_vec()).ok().and_then(|mut values| values.pop()).ok_or_else(unread)
    }
}

/// A picture on its way to the thread that writes it as a PNG.
struct Picture(Retained<objc2_core_graphics::CGImage>);
// SAFETY: a CGImage never changes, and may be read on any thread.
unsafe impl Send for Picture {}

impl Picture {
    fn png(self) -> Option<Vec<u8>> {
        let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &self.0);
        // SAFETY: an empty properties dictionary is valid for every file type.
        let png = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(png.to_vec())
    }
}

impl Native for Mac {
    fn mute(&self, muted: bool) -> Result<bool, String> {
        if !self.view.respondsToSelector(sel!(_setPageMuted:)) {
            return Err("This version of macOS cannot mute a page.".into());
        }
        // SAFETY: `_WKMediaMutedState` is an NSInteger of flags, the first of them sound.
        unsafe { msg_send![&*self.view, _setPageMuted: isize::from(muted)] }
        Ok(muted)
    }

    fn inspect(&self) {
        if !self.view.respondsToSelector(sel!(_inspector)) {
            return;
        }
        // SAFETY: `_WKInspector` has both; beside the page there is no room for it.
        unsafe {
            let inspector: Option<Retained<AnyObject>> = msg_send![&*self.view, _inspector];
            if let Some(inspector) = inspector {
                let _: () = msg_send![&*inspector, show];
                let _: () = msg_send![&*inspector, detach];
            }
        }
    }

    fn load(&self, url: &Url) {
        let Some(url) = NSURL::URLWithString(&NSString::from_str(url.as_str())) else { return };
        // SAFETY: on the main thread.
        unsafe { self.view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
    }

    fn back(&self) {
        // SAFETY: on the main thread.
        unsafe { self.view.goBack() };
    }

    fn forward(&self) {
        // SAFETY: on the main thread.
        unsafe { self.view.goForward() };
    }

    fn reload(&self) {
        // SAFETY: on the main thread.
        unsafe { self.view.reload() };
    }

    #[cfg(feature = "driver")]
    fn thumb(&self, back: bool, x: f64, y: f64) {
        use objc2_core_graphics::{CGEvent, CGEventField};
        for kind in [NSEventType::OtherMouseDown, NSEventType::OtherMouseUp] {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                self.in_window(x, y),
                NSEventModifierFlags::empty(),
                NSProcessInfo::processInfo().systemUptime(),
                self.window_number(),
                None,
                0,
                1,
                1.,
            );
            // AppKit makes an event without the number of its button.
            let Some(numbered) = event.and_then(|event| event.CGEvent()).and_then(|event| CGEvent::new_copy(Some(&event))) else { return };
            CGEvent::set_integer_value_field(Some(&numbered), CGEventField::MouseEventButtonNumber, if back { 3 } else { 4 });
            if let Some(event) = NSEvent::eventWithCGEvent(&numbered) {
                objc2_app_kit::NSApplication::sharedApplication(main_thread()).sendEvent(&event);
            }
        }
    }

    #[cfg(feature = "driver")]
    fn crash(&self) {
        // As a crash ends it: WebKit's own way to end the process is no crash to its delegate.
        let (process, _) = self.facts();
        if process > 0 {
            // SAFETY: a signal to the page's process.
            unsafe { libc::kill(process, libc::SIGKILL) };
        }
    }

    #[cfg(feature = "driver")]
    fn facts(&self) -> (i32, bool) {
        // SAFETY: getters of the view and of its inspector.
        unsafe {
            let inspector: Option<Retained<AnyObject>> = msg_send![&*self.view, _inspector];
            let inspected = inspector.is_some_and(|inspector| msg_send![&*inspector, isVisible]);
            (msg_send![&*self.view, _webProcessIdentifier], inspected)
        }
    }

    fn zoom(&self) -> f64 {
        // SAFETY: on the main thread.
        unsafe { self.view.pageZoom() }
    }

    fn store_cookies(&self, cookies: Vec<Cookie>, answer: async_channel::Sender<Result<Vec<String>, String>>) {
        // SAFETY: on the main thread.
        let store = unsafe { self.store().httpCookieStore() };
        let wanted: Vec<(String, Option<Retained<NSHTTPCookie>>)> = cookies.into_iter().map(|cookie| (cookie.host.clone(), made(cookie))).collect();
        let made: Vec<_> = wanted.iter().filter_map(|(_, cookie)| cookie.clone()).collect();
        let left = Rc::new(Cell::new(made.len()));
        let check = {
            let store = store.clone();
            let wanted = Rc::new(wanted);
            move || {
                let (wanted, answer) = (wanted.clone(), answer.clone());
                let read = RcBlock::new(move |stored: std::ptr::NonNull<NSArray<NSHTTPCookie>>| {
                    // SAFETY: WebKit passes the cookies it has.
                    let stored: HashSet<_> = unsafe { stored.as_ref() }.iter().map(|cookie| named(&cookie)).collect();
                    let refused = wanted.iter().filter(|(_, cookie)| cookie.as_ref().is_none_or(|cookie| !stored.contains(&named(cookie)))).map(|(host, _)| host.clone()).collect();
                    let _ = answer.try_send(Ok(refused));
                });
                // SAFETY: on the main thread, with a handler WebKit copies.
                unsafe { store.getAllCookies(&read) };
            }
        };
        if made.is_empty() {
            return check();
        }
        let check = Rc::new(check);
        for cookie in made {
            let (left, check) = (left.clone(), check.clone());
            let done = RcBlock::new(move || {
                left.set(left.get().saturating_sub(1));
                if left.get() == 0 {
                    check();
                }
            });
            // SAFETY: on the main thread, with a handler WebKit copies.
            unsafe { store.setCookie_completionHandler(&cookie, Some(&done)) };
        }
    }

    fn run(&self, world: &str, body: &str, answer: Answer<String>) {
        let answer = once(answer);
        let done = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            // SAFETY: WebKit passes a value, an error, or neither for `undefined`.
            let (value, error) = unsafe { (value.as_ref(), error.as_ref()) };
            answer(match error {
                Some(error) => Err(failure(error)),
                None => Ok(value.and_then(|value| value.downcast_ref::<NSString>()).map(|text| text.to_string()).unwrap_or_default()),
            });
        });
        // SAFETY: on the main thread, without arguments, with a handler WebKit copies.
        unsafe { self.view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(&NSString::from_str(body), None, None, &Mac::world(world), Some(&done)) };
    }

    fn evaluate(&self, source: &str, answer: Answer<Value>) {
        let answer = once(answer);
        let done = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            // SAFETY: WebKit passes a value, an error, or neither for `undefined`.
            let (value, error) = unsafe { (value.as_ref(), error.as_ref()) };
            answer(match (value, error) {
                (_, Some(error)) => Err(failure(error)),
                (Some(value), None) => json_of(value),
                (None, None) => Ok(Value::Null),
            });
        });
        // SAFETY: on the main thread, with a handler WebKit copies.
        unsafe { self.view.evaluateJavaScript_completionHandler(&NSString::from_str(source), Some(&done)) };
    }

    fn script(&self, world: &str, source: &str, main_frame: bool) {
        let mtm = main_thread();
        // SAFETY: on the main thread.
        unsafe {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(source),
                WKUserScriptInjectionTime::AtDocumentStart,
                main_frame,
                &Mac::world(world),
            );
            self.controller().addUserScript(&script);
        }
    }

    fn listen(&self, world: &str, name: &'static str) {
        self.names.borrow_mut().push((world.into(), name));
        // SAFETY: on the main thread, and once for each name: a second one would throw.
        unsafe { self.controller().addScriptMessageHandler_contentWorld_name(ProtocolObject::from_ref(&*self.delegate), &Mac::world(world), &NSString::from_str(name)) };
    }

    fn history(&self) -> (usize, usize) {
        // SAFETY: on the main thread.
        unsafe {
            let list = self.view.backForwardList();
            (list.backList().count(), list.forwardList().count())
        }
    }

    fn reload_fresh(&self) {
        // SAFETY: on the main thread.
        unsafe { self.view.reloadFromOrigin() };
    }

    fn stop(&self) {
        // SAFETY: on the main thread.
        unsafe { self.view.stopLoading() };
    }

    fn picture(&self, clip: Option<Clip>, answer: Answer<Vec<u8>>) {
        let none = || Failed::Other("The page gave no picture.".into());
        let answer = once(answer);
        let (send, png) = async_channel::bounded::<Option<Vec<u8>>>(1);
        let done = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            // SAFETY: WebKit passes an image or null; the picture's own size is asked for.
            let picture = unsafe { image.as_ref().and_then(|image| image.CGImageForProposedRect_context_hints(null_mut(), None, None)) }.map(Picture);
            let send = send.clone();
            match picture {
                Some(picture) => drop(task::spawn_blocking(move || drop(send.try_send(picture.png())))),
                None => drop(send.try_send(None)),
            }
        });
        // SAFETY: on the main thread, with a configuration and a handler WebKit copies.
        unsafe {
            let configuration = WKSnapshotConfiguration::new(main_thread());
            if let Some(clip) = clip {
                configuration.setRect(CGRect::new(CGPoint::new(clip.x, clip.y), CGSize::new(clip.width, clip.height)));
                configuration.setSnapshotWidth(Some(&NSNumber::new_f64((clip.width * clip.scale).max(1.))));
            }
            self.view.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &done);
        }
        let Some(engine) = self.delegate.ivars().engine.upgrade() else { return };
        engine.later(async move { png.recv().await.ok().flatten() }, move |png| answer(png.ok_or_else(none)));
    }

    fn hovers(&self) -> bool {
        self.view.window().is_some_and(|window| window.isKeyWindow())
    }

    fn pointer(&self, pointer: Pointer) {
        let kind = match (pointer.kind, pointer.button, pointer.held) {
            (Press::Down, Button::Right, _) => NSEventType::RightMouseDown,
            (Press::Up, Button::Right, _) => NSEventType::RightMouseUp,
            (Press::Down, ..) => NSEventType::LeftMouseDown,
            (Press::Up, ..) => NSEventType::LeftMouseUp,
            (Press::Move, _, Button::Left) => NSEventType::LeftMouseDragged,
            (Press::Move, _, Button::Right) => NSEventType::RightMouseDragged,
            (Press::Move, ..) => NSEventType::MouseMoved,
        };
        let pressure = if pointer.kind == Press::Down || pointer.held != Button::None { 1. } else { 0. };
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            self.in_window(pointer.x, pointer.y),
            NSEventModifierFlags::empty(),
            NSProcessInfo::processInfo().systemUptime(),
            self.window_number(),
            None,
            0,
            pointer.clicks as isize,
            pressure,
        );
        let Some(event) = event else { return };
        match kind {
            NSEventType::LeftMouseDown => self.view.mouseDown(&event),
            NSEventType::LeftMouseUp => self.view.mouseUp(&event),
            NSEventType::LeftMouseDragged => self.view.mouseDragged(&event),
            NSEventType::RightMouseDown => self.view.rightMouseDown(&event),
            NSEventType::RightMouseUp => self.view.rightMouseUp(&event),
            NSEventType::RightMouseDragged => self.view.rightMouseDragged(&event),
            _ => self.view.mouseMoved(&event),
        }
    }

    fn key(&self, key: &KeyPress) {
        if !key.up
            && let Some(command) = key.commands.first()
        {
            let command = match command.as_str() {
                "selectAll" => sel!(selectAll:),
                "copy" => sel!(copy:),
                "cut" => sel!(cut:),
                "paste" => sel!(paste:),
                "undo" => sel!(undo:),
                "redo" => sel!(redo:),
                _ => return,
            };
            // SAFETY: the view answers to these editing commands, which take their sender.
            let _: Bool = unsafe { msg_send![&*self.view, tryToPerform: command, with: None::<&AnyObject>] };
            return;
        }
        let (code, characters) = mac_key(key);
        let mut held = NSEventModifierFlags::empty();
        for (on, flag) in [(key.shift, NSEventModifierFlags::Shift), (key.control, NSEventModifierFlags::Control), (key.alt, NSEventModifierFlags::Option), (key.meta, NSEventModifierFlags::Command)] {
            held.set(flag, on);
        }
        let characters = NSString::from_str(&characters);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            if key.up { NSEventType::KeyUp } else { NSEventType::KeyDown },
            NSPoint::new(0., 0.),
            held,
            NSProcessInfo::processInfo().systemUptime(),
            self.window_number(),
            None,
            &characters,
            &characters,
            false,
            code,
        );
        let Some(event) = event else { return };
        if key.up { self.view.keyUp(&event) } else { self.view.keyDown(&event) }
    }

    fn insert(&self, text: &str) {
        let text = NSString::from_str(text);
        // SAFETY: the view is an NSTextInputClient; an empty place far off means the selection.
        unsafe { msg_send![&*self.view, insertText: &*text, replacementRange: NSRange::new(NSNotFound as usize, 0)] }
    }

    fn clear_cookies(&self, answer: Answer<()>) {
        self.clear(&["WKWebsiteDataTypeCookies"], answer);
    }

    fn clear_cache(&self, answer: Answer<()>) {
        self.clear(&["WKWebsiteDataTypeDiskCache", "WKWebsiteDataTypeMemoryCache"], answer);
    }

    fn follow_requests(&self) {
        if self.view.respondsToSelector(sel!(_setResourceLoadDelegate:)) {
            // SAFETY: the delegate answers to the methods of `_WKResourceLoadDelegate` it has, and is taken off in `drop`.
            unsafe { msg_send![&*self.view, _setResourceLoadDelegate: &*self.delegate] }
        }
    }

    fn dialog(&self, kind: Kind, message: &str, default: &str, answer: DialogAnswer) {
        let mtm = main_thread();
        let Some(window) = self.view.window() else { return answer(false, None) };
        let host = address(&self.view).and_then(|url| url.host_str().map(String::from));
        let alert = NSAlert::new(mtm);
        let (title, message, accept) = match kind {
            Kind::BeforeUnload => ("Leave site?".to_string(), "Changes that you made may not be saved.", "Leave"),
            _ => (host.map_or_else(|| "This page says".into(), |host| format!("{host} says")), message, "OK"),
        };
        alert.setMessageText(&NSString::from_str(&title));
        alert.setInformativeText(&NSString::from_str(message));
        alert.addButtonWithTitle(&NSString::from_str(accept));
        if kind != Kind::Alert {
            alert.addButtonWithTitle(ns_string!("Cancel"));
        }
        let field = (kind == Kind::Prompt).then(|| {
            let field = NSTextField::textFieldWithString(&NSString::from_str(default), mtm);
            field.setFrame(NSRect::new(NSPoint::new(0., 0.), NSSize::new(280., 24.)));
            alert.setAccessoryView(Some(&field));
            alert.window().setInitialFirstResponder(Some(&field));
            field
        });
        let answer = once(move |(accepted, text): (bool, Option<String>)| answer(accepted, text));
        let done = RcBlock::new(move |pressed: NSModalResponse| {
            answer((pressed == NSAlertFirstButtonReturn, field.as_ref().map(|field| field.stringValue().to_string())));
        });
        alert.beginSheetModalForWindow_completionHandler(&window, Some(&done));
    }

    fn files(&self, multiple: bool, directories: bool, answer: FilesAnswer) {
        let panel = NSOpenPanel::openPanel(main_thread());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(directories);
        panel.setAllowsMultipleSelection(multiple);
        let chosen = panel.clone();
        let answer = once(answer);
        let done = RcBlock::new(move |pressed: NSModalResponse| {
            let files = (pressed == NSModalResponseOK).then(|| chosen.URLs().iter().filter_map(|url| url.path()).map(|path| PathBuf::from(path.to_string())).collect());
            answer(files);
        });
        match self.view.window() {
            Some(window) => panel.beginSheetModalForWindow_completionHandler(&window, &done),
            None => done.call((0,)),
        }
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        // SAFETY: on the main thread; each name was added once and each key is observed once.
        unsafe {
            if let Some(monitor) = &self.thumbs {
                NSEvent::removeMonitor(monitor);
            }
            self.view.stopLoading();
            self.view.setNavigationDelegate(None);
            self.view.setUIDelegate(None);
            save_cookies(&self.view.configuration().websiteDataStore());
            if self.view.respondsToSelector(sel!(_setResourceLoadDelegate:)) {
                let _: () = msg_send![&*self.view, _setResourceLoadDelegate: None::<&AnyObject>];
            }
            for key in WATCHED {
                self.view.removeObserver_forKeyPath(&self.delegate, &NSString::from_str(key));
            }
            let controller = self.controller();
            for (world, name) in self.names.take() {
                controller.removeScriptMessageHandlerForName_contentWorld(&NSString::from_str(name), &Mac::world(&world));
            }
        }
    }
}

/// The key code and the characters AppKit gives a key, from the Windows code the protocol names it with.
fn mac_key(key: &KeyPress) -> (u16, String) {
    let special: HashMap<u32, (u16, &str)> = HashMap::from([
        (13, (36, "\r")),
        (27, (53, "\u{1b}")),
        (9, (48, if key.shift { "\u{19}" } else { "\t" })),
        (8, (51, "\u{7f}")),
        (46, (117, "\u{f728}")),
        (45, (114, "\u{f746}")),
        (38, (126, "\u{f700}")),
        (40, (125, "\u{f701}")),
        (37, (123, "\u{f702}")),
        (39, (124, "\u{f703}")),
        (33, (116, "\u{f72c}")),
        (34, (121, "\u{f72d}")),
        (36, (115, "\u{f729}")),
        (35, (119, "\u{f72b}")),
        (32, (49, " ")),
        (16, (56, "")),
        (17, (59, "")),
        (18, (58, "")),
        (91, (55, "")),
        (112, (122, "\u{f704}")),
        (113, (120, "\u{f705}")),
        (114, (99, "\u{f706}")),
        (115, (118, "\u{f707}")),
        (116, (96, "\u{f708}")),
        (117, (97, "\u{f709}")),
        (118, (98, "\u{f70a}")),
        (119, (100, "\u{f70b}")),
        (120, (101, "\u{f70c}")),
        (121, (109, "\u{f70d}")),
        (122, (103, "\u{f70e}")),
        (123, (111, "\u{f70f}")),
    ]);
    // A character has the Windows code of its letter, so the special ones are told apart by their longer names.
    if key.key.chars().count() > 1 || key.key == " " {
        return special.get(&key.code).map_or((0, String::new()), |(code, text)| (*code, (*text).into()));
    }
    const LETTERS: [(char, u16); 36] = [
        ('a', 0),
        ('b', 11),
        ('c', 8),
        ('d', 2),
        ('e', 14),
        ('f', 3),
        ('g', 5),
        ('h', 4),
        ('i', 34),
        ('j', 38),
        ('k', 40),
        ('l', 37),
        ('m', 46),
        ('n', 45),
        ('o', 31),
        ('p', 35),
        ('q', 12),
        ('r', 15),
        ('s', 1),
        ('t', 17),
        ('u', 32),
        ('v', 9),
        ('w', 13),
        ('x', 7),
        ('y', 16),
        ('z', 6),
        ('0', 29),
        ('1', 18),
        ('2', 19),
        ('3', 20),
        ('4', 21),
        ('5', 23),
        ('6', 22),
        ('7', 26),
        ('8', 28),
        ('9', 25),
    ];
    let letter = char::from_u32(key.code).map(|letter| letter.to_ascii_lowercase());
    let code = LETTERS.iter().find(|(known, _)| Some(*known) == letter).map_or(0, |(_, code)| *code);
    (code, key.key.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_keeps_its_store_and_no_two_share_one() {
        let id = |path: &str| store_id(std::path::Path::new(path));
        assert_eq!(id("/a/browser-data/default"), id("/a/browser-data/default"));
        assert_ne!(id("/a/browser-data/default"), id("/a/browser-data/profile-1"));
        let id = id("/a/browser-data/default");
        assert_eq!((id[6] >> 4, id[8] >> 6), (4, 2), "a random UUID by its version and variant");
    }

    #[test]
    fn a_key_is_the_one_on_the_mac_keyboard() {
        let key = |key: &str, code: u32, shift: bool| mac_key(&KeyPress { key: key.into(), code, shift, ..Default::default() });
        assert_eq!(key("Enter", 13, false), (36, "\r".into()));
        assert_eq!(key("Tab", 9, true), (48, "\u{19}".into()));
        assert_eq!(key("a", 65, false), (0, "a".into()));
        assert_eq!(key("T", 84, true), (17, "T".into()));
        assert_eq!(key("F5", 116, false), (96, "\u{f708}".into()));
        // "t" has F5's code in lower case, "ł" none at all.
        assert_eq!((key("t", 84, false), key("ł", 0, false)), ((17, "t".into()), (0, "ł".into())));
        assert_eq!(key(" ", 32, false), (49, " ".into()));
    }
}
