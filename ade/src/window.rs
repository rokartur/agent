//! The main window, and a tab in a window of its own: how they open, close and give the tab back.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use ade_core::layout::Tab;
use ade_host::Leave;
use ade_host::shell::WindowState;
use tauri::webview::{PageLoadEvent, PageLoadPayload, PermissionKind, PermissionResponse};
use tauri::{AppHandle, DynRuntime, Emitter as _, Manager as _, Webview, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::shell::host;

type Builder<'a> = WebviewWindowBuilder<'a, DynRuntime, AppHandle>;

const RECOVERY: &str = "startup-recovery.html";

/// The page runs, so it answers what it is asked before the window closes.
static ANSWERS: AtomicBool = AtomicBool::new(false);
/// The user wants to see the main window; the login item starts without.
static WANTED: AtomicBool = AtomicBool::new(true);
/// The windows whose page said that all the user wrote in it is saved. One that said nothing yet holds a logout back.
static SAVED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

pub fn answers() {
    ANSWERS.store(true, Ordering::Relaxed);
}

pub fn wanted() {
    WANTED.store(true, Ordering::Relaxed);
}

/// The calling page began or finished saving what the user wrote in it.
#[tauri::command]
pub fn unsaved(window: WebviewWindow, unsaved: bool) {
    let mut saved = SAVED.lock().unwrap();
    if unsaved {
        saved.remove(window.label());
    } else {
        saved.insert(window.label().into());
    }
}

/// A window as all of them are. It stays hidden until its page is drawn (`loaded`), so no empty one flashes.
fn builder<'a>(app: &'a AppHandle, label: &str, page: String, size: (f64, f64)) -> Builder<'a> {
    #[cfg(not(target_os = "macos"))]
    let recovery = page == RECOVERY;
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(ade_host::shell::PRODUCT)
        .inner_size(size.0, size.1)
        // As in T3 Code.
        .min_inner_size(400., 360.)
        .visible(false)
        .devtools(cfg!(debug_assertions))
        .general_autofill_enabled(false)
        // With Tauri's own handler WKWebView and WebView2 never give the page its drag and drop events.
        .disable_drag_drop_handler()
        // What the page saves through a link goes to the folder of downloads, under a name of its own.
        .on_download(|_, _| true);
    // The lights stand in the middle of the page's title bar, 52 px high.
    #[cfg(target_os = "macos")]
    let builder = builder.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true).traffic_light_position(tauri::LogicalPosition::new(16., 28.)).allow_link_preview(false);
    // The page draws the title bar and its buttons (`window-caption.tsx`); the recovery page has none.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(recovery);
    // WebKit suspends a page hidden for some minutes, and with it the automatic pull and the provider checks.
    #[cfg(target_os = "macos")]
    let builder = builder.background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
    #[cfg(windows)]
    let builder = builder.initialization_script(crate::drops::SCRIPT).data_directory(ade_host::root().join("webview2"));
    // WebKit has no media query for it.
    #[cfg(target_os = "macos")]
    let builder = if objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency() {
        builder.initialization_script("document.documentElement.dataset.reduceTransparency = '';")
    } else {
        builder
    };
    // WebKit keeps a page's storage by the user, not by HOME: a test's app must not read or write the user's.
    #[cfg(target_os = "macos")]
    let builder = if ade_host::harness() { builder.profile_identifier(crate::pages::store_id(&ade_host::root())) } else { builder };
    builder
}

pub fn main(app: &AppHandle, root: &Path, bench: bool, hidden: bool) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    {
        objc2_app_kit::NSWindow::setAllowsAutomaticWindowTabbing(false, objc2::MainThreadMarker::new().expect("setup runs on the main thread"));
        // WebKit checks no spelling until an app says so; a choice made in the menu of a field goes over this.
        let checks = objc2_foundation::NSDictionary::from_slices(
            &[objc2_foundation::ns_string!("WebContinuousSpellCheckingEnabled")],
            &[&*objc2_foundation::NSNumber::new_bool(true) as &objc2::runtime::AnyObject],
        );
        // SAFETY: the dictionary holds a number, which defaults take.
        unsafe { objc2_foundation::NSUserDefaults::standardUserDefaults().registerDefaults(&checks) };
    }
    WANTED.store(!hidden, Ordering::Relaxed);
    let mut builder = builder(app, "main", "index.html".into(), (1100., 780.)).center().incognito(bench);
    // `scripts/bench.sh` slows one side's frames to see a budget fail.
    if bench && let Some(slow) = std::env::var("ADE_BENCH_SLOW_FRAME_MS").ok().and_then(|slow| slow.parse::<u32>().ok()) {
        builder = builder.initialization_script(format!("(function burn() {{ const end = performance.now() + {slow}; while (performance.now() < end); requestAnimationFrame(burn); }})();"));
    }
    if !bench && let Some(script) = crate::storage::takeover(root) {
        builder = builder.initialization_script(script);
    }
    opened(&builder.build()?);
    Ok(())
}

/// The window of a store that cannot be read: it says so, and nothing else of Agent runs.
pub fn recovery(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    crate::menu::set_recovery(app)?;
    builder(app, "main", RECOVERY.into(), (560., 390.)).title("Agent recovery").center().build()?;
    Ok(())
}

fn opened(window: &WebviewWindow) {
    host(window.app_handle()).opened(window.label(), WindowState::default());
    crate::drops::follow(window);
    #[cfg(not(target_os = "linux"))]
    if let Err(error) = window.with_webview(|webview| tune(webview.downcast_ref().expect("the runtime is wry"))) {
        eprintln!("ade: the web view keeps its own settings: {error}");
    }
}

/// Without this WebKit puts a "Paste" button up before the page reads the clipboard, and lets it write only from a click.
#[cfg(target_os = "macos")]
fn tune(webview: &tauri_runtime_wry::Webview) {
    use objc2::runtime::NSObjectProtocol as _;
    use objc2::{msg_send, sel};
    // SAFETY: the window's own web view, on the main thread; the setters are WebKit's private ones and may go.
    unsafe {
        let Some(view) = webview.inner().cast::<objc2_web_kit::WKWebView>().as_ref() else { return };
        let preferences = view.configuration().preferences();
        if preferences.respondsToSelector(sel!(_setDOMPasteAllowed:)) && preferences.respondsToSelector(sel!(_setJavaScriptCanAccessClipboard:)) {
            let _: () = msg_send![&*preferences, _setJavaScriptCanAccessClipboard: true];
            let _: () = msg_send![&*preferences, _setDOMPasteAllowed: true];
        }
    }
}

/// WebKit leaves a page's garbage for long, 38 to 87 MB after 12 opened threads. The collector is its private one and
/// may go.
#[cfg(target_os = "macos")]
fn collect_garbage(webview: &tauri_runtime_wry::Webview) {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol as _};
    use objc2::{msg_send, sel};
    // SAFETY: the window's own web view, on the main thread; the method takes and returns nothing.
    unsafe {
        let Some(view) = webview.inner().cast::<objc2_web_kit::WKWebView>().as_ref() else { return };
        let pool: Retained<NSObject> = msg_send![&*view.configuration(), processPool];
        if pool.respondsToSelector(sel!(_garbageCollectJavaScriptObjectsForTesting)) {
            let _: () = msg_send![&*pool, _garbageCollectJavaScriptObjectsForTesting];
        }
    }
}

/// Else Ctrl+F, Ctrl+P, Ctrl+R and the like are the browser's before the page hears of them.
#[cfg(windows)]
fn tune(webview: &tauri_runtime_wry::Webview) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
    use windows::core::Interface as _;
    // SAFETY: on the web view's own thread.
    let kept = unsafe { webview.controller().CoreWebView2().and_then(|view| view.Settings()?.cast::<ICoreWebView2Settings3>()?.SetAreBrowserAcceleratorKeysEnabled(false)) };
    if let Err(error) = kept {
        eprintln!("ade: the browser's keys stay on: {error}");
    }
}

pub fn loaded(webview: &Webview, payload: &PageLoadPayload<'_>) {
    if payload.event() == PageLoadEvent::Started {
        SAVED.lock().unwrap().remove(webview.label());
        crate::voices::stop(webview.label());
        // The recovery window starts without the host's parts.
        if let Some(speech) = host(webview.app_handle()).try_state::<ade_host::speech::Speech>() {
            speech.forget_window(webview.label());
        }
    }
    if payload.event() == PageLoadEvent::Finished && (webview.label() != "main" || WANTED.load(Ordering::Relaxed)) {
        let window = webview.window();
        if !window.is_visible().unwrap_or(true) {
            let _ = window.show().and_then(|()| window.set_focus());
        }
    }
}

/// The app's own windows read the clipboard without a question: "Paste" of the terminal's menu does.
pub fn permission(label: &str, kind: PermissionKind) -> PermissionResponse {
    if kind == PermissionKind::ClipboardRead && (label == "main" || label.starts_with("pop-")) { PermissionResponse::Allow } else { PermissionResponse::Default }
}

pub fn heard(app: &AppHandle, label: &str, event: &WindowEvent) {
    let host = host(app);
    let known = || host.window(label).and_then(|window| window.status().ok());
    match event {
        WindowEvent::Focused(focused) => {
            if let Some(state) = known() {
                host.opened(label, WindowState { focused: *focused, ..state });
            }
            // The user looks elsewhere, so the pause of a collection is not seen.
            #[cfg(target_os = "macos")]
            if !focused && let Some(window) = app.get_webview_window(label) {
                let _ = window.with_webview(|webview| collect_garbage(webview.downcast_ref().expect("the runtime is wry")));
            }
        }
        WindowEvent::Resized(_) => {
            if let (Some(state), Some(window)) = (known(), app.get_webview_window(label)) {
                host.opened(label, WindowState { fullscreen: window.is_fullscreen().unwrap_or(state.fullscreen), ..state });
            }
        }
        WindowEvent::ThemeChanged(_) => crate::pages::look(app),
        WindowEvent::CloseRequested { api, .. } if label == "main" && !may_close(app) => api.prevent_close(),
        WindowEvent::Destroyed => {
            crate::pages::window_closed(app, label);
            crate::voices::stop(label);
            SAVED.lock().unwrap().remove(label);
            if known().is_some() {
                ade_host::window_closed(&host, label);
            }
            // The main window holds what the others came from.
            if label == "main" {
                host.exit(0);
            }
        }
        _ => {}
    }
}

/// Whether the main window may go at once. Else it hides, or its page saves first and then quits by itself.
fn may_close(app: &AppHandle) -> bool {
    let host = host(app);
    if ade_host::window::is_exiting() || !ANSWERS.load(Ordering::Relaxed) || host.window("main").is_none() {
        return true;
    }
    match crate::tray::closing(app) {
        Leave::Now => drop(host.emit_to("main", "quit-menu", ())),
        Leave::Ask => drop(host.emit_to("main", "quit", ())),
        Leave::Hide => {
            #[cfg(target_os = "macos")]
            let _ = app.hide();
            #[cfg(not(target_os = "macos"))]
            let _ = app.get_webview_window("main").map(|window| window.hide());
        }
    }
    false
}

/// Tao's delegate has no `applicationShouldTerminate:`, so the Dock, a logout or another app would end Agent without a
/// question and lose what is not saved.
#[cfg(target_os = "macos")]
pub fn answer_termination(app: &AppHandle) {
    use std::sync::OnceLock;

    use objc2::ffi::class_addMethod;
    use objc2::runtime::{AnyObject, Imp, Sel};
    use objc2::{msg_send, sel};

    static APP: OnceLock<AppHandle> = OnceLock::new();
    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        // NSTerminateNow is 1, NSTerminateCancel 0.
        APP.get().is_none_or(may_end) as usize
    }
    let _ = APP.set(app.clone());
    let application = objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new().expect("setup runs on the main thread"));
    // SAFETY: the method has the signature AppKit calls it with (an NSUInteger for the sender), and is added to the class
    // of tao's delegate on the thread that calls it.
    unsafe {
        let delegate: *mut AnyObject = msg_send![&application, delegate];
        if let Some(delegate) = delegate.as_ref() {
            let class = std::ptr::from_ref(delegate.class()).cast_mut();
            let method: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize = should_terminate;
            class_addMethod(class, sel!(applicationShouldTerminate:), std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize, Imp>(method), c"Q@:@".as_ptr());
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn all_saved(windows: &[String], saved: &HashSet<String>) -> bool {
    windows.iter().all(|window| saved.contains(window))
}

/// Whether the app may end at once. Else its page asks the user or saves first, and then quits by itself.
#[cfg(target_os = "macos")]
fn may_end(app: &AppHandle) -> bool {
    let host = host(app);
    if ade_host::window::is_exiting() || !ANSWERS.load(Ordering::Relaxed) || host.window("main").is_none() {
        return true;
    }
    let labels = host.windows().iter().map(|window| window.label().to_string()).collect::<Vec<_>>();
    if !ade_host::window::working(host.state()) && all_saved(&labels, &SAVED.lock().unwrap()) {
        ade_host::window::exiting();
        return true;
    }
    let asks = ade_host::quitting(&host) == Leave::Ask;
    let _ = host.emit_to("main", if asks { "quit" } else { "quit-menu" }, ());
    false
}

/// Shows `tab` in a window of its own; when that window closes, the main window gets the tab back with `popped_in`.
/// Async: on Windows a window made by a command on the main thread waits for that thread.
#[tauri::command]
pub async fn pop_out(app: AppHandle, tab: Tab, title: String, session: Option<String>) -> Result<String, String> {
    let label = ade_host::window::next_pop_out();
    let query = serde_json::to_string(&tab).map_err(|error| error.to_string())?;
    // JSON quoting keeps numeric ids texts in the page's router.
    let owner = serde_json::to_string(&session).map_err(|error| error.to_string())?;
    let page = format!("index.html#/pop-out?tab={}&session={}", encode(&query), encode(&owner));
    // T3 Code's size, or what the screen has room for.
    let builder = builder(&app, &label, page, (1080., 800.)).title(title).prevent_overflow();
    let window = builder.build().map_err(|error| error.to_string())?;
    opened(&window);
    #[cfg(not(target_os = "macos"))]
    crate::app_icon::restore(&app, &host(&app));
    let main = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) && !ade_host::window::is_exiting() {
            let _ = main.emit_to("main", "popped_in", &tab);
        }
    });
    Ok(label)
}

fn popped(window: &WebviewWindow, label: &str) -> Result<WebviewWindow, String> {
    if window.label() != "main" || !label.starts_with("pop-") {
        return Err("Only the main window can ask for a detached tab.".into());
    }
    window.get_webview_window(label).ok_or_else(|| "The separate window is no longer open.".into())
}

/// Brings a tab's own window to the front.
#[tauri::command]
pub fn reveal_pop_out(window: WebviewWindow, label: String) -> Result<(), String> {
    let popup = popped(&window, &label)?;
    popup.unminimize().and_then(|()| popup.show()).and_then(|()| popup.set_focus()).map_err(|error| error.to_string())
}

/// Asks a tab's own window to save its drafts and come back.
#[tauri::command]
pub fn request_pop_in(window: WebviewWindow, label: String, session: String) -> Result<(), String> {
    popped(&window, &label)?.emit_to(&label, "return_pop_out", serde_json::json!({ "session": session })).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn return_pop_out(window: WebviewWindow, focus: bool) -> Result<(), String> {
    if !window.label().starts_with("pop-") {
        return Err("Only a separate window can return a tab.".into());
    }
    let main = window.get_webview_window("main").ok_or("The main window is no longer open.")?;
    window.destroy().map_err(|error| error.to_string())?;
    if focus {
        let _ = main.unminimize().and_then(|()| main.set_focus());
    }
    Ok(())
}

/// What a separate window cannot show itself: the main window comes to the front and does it, once its page has checked
/// the request (`pop-out-requests.tsx`).
#[tauri::command]
pub fn ask_main(window: WebviewWindow, request: serde_json::Value) -> Result<(), String> {
    if !window.label().starts_with("pop-") {
        return Err("Only a separate window can ask the main window.".into());
    }
    let main = window.get_webview_window("main").ok_or("The main window is no longer open.")?;
    ade_host::desktop::raise(&host(window.app_handle()));
    main.emit_to("main", "pop_out_asks", request).map_err(|error| error.to_string())
}

/// A separate window has saved what is its own: the main window's page saves the rest and quits without a question.
#[tauri::command]
pub fn quit_from_pop_out(window: WebviewWindow) -> Result<(), String> {
    if !window.label().starts_with("pop-") {
        return Err("Only a separate window can ask the main window.".into());
    }
    let main = window.get_webview_window("main").ok_or("The main window is no longer open.")?;
    main.emit_to("main", "quit-menu", ()).map_err(|error| error.to_string())
}

/// The app saves and quits: its windows go out of sight, or come back when it stays open. As in T3 Code they keep the
/// keyboard on macOS, so the repeats of a held Cmd+Q reach no other app.
#[tauri::command]
pub fn conceal_windows(app: AppHandle, concealed: bool) -> Result<(), String> {
    app.webview_windows().values().try_for_each(|window| conceal(window, concealed)).map_err(|error| error.to_string())?;
    if !concealed {
        ade_host::desktop::raise(&host(&app));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn conceal(window: &WebviewWindow, concealed: bool) -> tauri::Result<()> {
    if concealed && window.is_fullscreen()? {
        window.set_fullscreen(false)?;
    }
    // SAFETY: the open window's own NSWindow, on the main thread, where a command that is not async runs.
    if let Some(native) = unsafe { window.ns_window()?.cast::<objc2_app_kit::NSWindow>().as_ref() } {
        native.setAlphaValue(if concealed { 0. } else { 1. });
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn conceal(window: &WebviewWindow, concealed: bool) -> tauri::Result<()> {
    if concealed { window.hide() } else { window.show() }
}

/// What two presses on a title bar do is the user's choice in System Settings, which Tauri's own script does not ask.
#[cfg(target_os = "macos")]
#[tauri::command]
pub fn press_title_twice(window: WebviewWindow) -> Result<(), String> {
    let chosen = objc2_foundation::NSUserDefaults::standardUserDefaults().stringForKey(objc2_foundation::ns_string!("AppleActionOnDoubleClick"));
    match chosen.map(|chosen| chosen.to_string()).as_deref() {
        Some("None") => Ok(()),
        Some("Minimize") => window.minimize(),
        _ if window.is_maximized().unwrap_or(false) => window.unmaximize(),
        _ => window.maximize(),
    }
    .map_err(|error| error.to_string())
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub fn press_title_twice() {}

/// Percent-encodes everything but letters and digits, for a query value.
fn encode(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_has_not_said_it_is_saved_holds_the_end_back() {
        let windows = ["main".to_string(), "pop-1".to_string()];
        assert!(!all_saved(&windows, &HashSet::new()));
        assert!(!all_saved(&windows, &HashSet::from(["main".to_string()])));
        assert!(all_saved(&windows, &HashSet::from(windows.clone())));
    }
}
