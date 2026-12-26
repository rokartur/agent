//! What a window of the app needs on Linux that `tauri-runtime-cef` leaves to the application: the two findings L-01 and L-02 of
//! `plans/ade-t3-evidence/linux.md`, with the traces and the tests in `plans/ade-t3-evidence/linux-window.md`.
//!
//! * [`focus`], L-01 (tauri-apps/tauri#16251, #16351): under a window manager GTK takes the X input focus for a window of its
//!   own, so the keys never reach Chromium. One thread for each window gives the focus to Chromium's window when GTK has just
//!   taken it. It selects no key events, grabs nothing, and touches nothing outside the window's own tree. The same thread keeps
//!   the app's page under the browser tabs, which Chromium raises over them once.
//! * [`idle`], L-02 (tauri-apps/tauri#16189): a work source Chromium leaves on the default GLib context keeps the main thread at
//!   100 % of a core while the app is idle. It is destroyed once, after CEF started.
//!
//! The wiring, in `main.rs`: `.on_window_event(linux_window::on_window_event)` on the builder, and `linux_window::start(app.handle())`
//! in `setup`. Both do nothing off Linux. `ADE_LINUX_WINDOW` names the fixes to run (`focus`, `idle`, comma separated; `off` for
//! none; unset for both): a switch to tell what one of them does, not a setting.

#[cfg(target_os = "linux")]
mod focus;
#[cfg(target_os = "linux")]
mod idle;
#[cfg(target_os = "linux")]
mod policy;
#[cfg(target_os = "linux")]
pub mod sandbox;

use tauri::{AppHandle, Runtime, Window, WindowEvent};

/// Chromium 156 aborts if the pathname plus the terminating NUL exceeds sun_path[108].
pub fn singleton_fits(tmp: &std::path::Path) -> bool {
    tmp.join("org.chromium.Chromium.XXXXXX/SingletonSocket").as_os_str().len() < 108
}

#[test]
fn singleton_limit_counts_bytes_and_the_separator() {
    use std::path::Path;
    let limit = 107 - "/org.chromium.Chromium.XXXXXX/SingletonSocket".len();
    let exact = format!("/{}", "x".repeat(limit - 1));
    assert!(singleton_fits(Path::new(&exact)));
    assert!(singleton_fits(Path::new(&format!("{exact}/"))));
    assert!(!singleton_fits(Path::new(&format!("{exact}x"))));
    assert!(!singleton_fits(Path::new(&format!("/{}", "ą".repeat(limit / 2 + 1)))));
}

/// Reads the system's fonts before CEF starts. Otherwise Pango reads them on a thread of its own, with `getenv` for each font
/// file, while Chromium sets variables for its sandbox: glibc then moves the environment under that thread, a SIGSEGV at start.
#[cfg(target_os = "linux")]
pub fn load_fonts() {
    #[link(name = "fontconfig")]
    unsafe extern "C" {
        fn FcInit() -> std::ffi::c_int;
    }
    // SAFETY: takes no arguments, and only the first call loads the configuration. A failure is Pango's to report.
    unsafe { FcInit() };
}

/// Starts what a Linux window needs once CEF is up. Call it from `setup`, which runs on the main thread inside the event loop.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager as _;

        if runs("idle") {
            match idle::quiet_main_loop() {
                0 => eprintln!("ade: linux window: Chromium has no idle GLib source on the main loop to stop"),
                stopped => eprintln!("ade: linux window: stopped {stopped} idle GLib source of Chromium's that kept the main thread busy (tauri-apps/tauri#16189)"),
            }
        }
        if runs("focus") {
            for (label, window) in app.windows() {
                watch(label, window);
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// For `Builder::on_window_event`: a window the app opens later (a pop-out) gets its keyboard watch with its first event, and the
/// watch ends with the window.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    #[cfg(target_os = "linux")]
    if runs("focus") {
        match event {
            WindowEvent::Destroyed => forget(window.label()),
            // Every event of every window comes through here (a resize makes dozens): nothing is allocated for a window that has its watch.
            _ if is_watched(window.label()) => {}
            _ => watch(window.label().to_string(), window.clone()),
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (window, event);
}

/// The runtime creates its X11 host and the browser on separate connections. A flush
/// on the first connection does not guarantee Chromium can already use the parent.
/// Keep the same label for the window and webview so Tauri treats them as one.
#[cfg(target_os = "linux")]
pub fn pop_out(app: &AppHandle, label: &str, title: String, url: tauri::WebviewUrl) -> Result<Window, String> {
    let window = tauri::window::WindowBuilder::new(app, label).title(title).inner_size(720., 560.).build().map_err(|error| error.to_string())?;
    let attach = || {
        let parent = xid(&window).ok_or("Could not identify the new X11 window.")?;
        focus::wait_for_host(parent).map_err(|error| error.to_string())?;
        window.add_child(tauri::webview::WebviewBuilder::new(label, url).devtools(crate::desktop::DEVTOOLS).auto_resize()).map_err(|error| error.to_string())
    };
    if let Err(error) = attach() {
        let _ = window.destroy();
        return Err(format!("The tab stays here. {error}"));
    }
    Ok(window)
}

/// Whether the fix called `fix` runs.
#[cfg(target_os = "linux")]
fn runs(fix: &str) -> bool {
    runs_by(std::env::var("ADE_LINUX_WINDOW").ok().as_deref(), fix)
}

#[cfg(target_os = "linux")]
fn runs_by(setting: Option<&str>, fix: &str) -> bool {
    match setting {
        None => true,
        Some(list) => list.split(',').any(|item| item.trim() == fix),
    }
}

/// The labels of the windows that have a keeper.
#[cfg(target_os = "linux")]
fn watched() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static WATCHED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    WATCHED.get_or_init(Default::default)
}

#[cfg(target_os = "linux")]
fn is_watched(label: &str) -> bool {
    watched().lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(label)
}

#[cfg(target_os = "linux")]
fn forget(label: &str) {
    watched().lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(label);
}

/// Starts the keyboard watch of a window, once for each label. The window's X id comes from the runtime's main thread, so it is
/// asked on a thread of its own: a call from inside the event loop's own callback must not wait for that loop.
#[cfg(target_os = "linux")]
fn watch<W: raw_window_handle::HasWindowHandle + Send + 'static>(label: String, window: W) {
    if !watched().lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(label.clone()) {
        return;
    }
    let spawned = std::thread::Builder::new().name("ade-focus-keeper-start".into()).spawn({
        let label = label.clone();
        move || match xid(&window) {
            Some(xid) => focus::attach(xid),
            // Not an X11 window (a Wayland session of GDK), or already gone: nothing to watch, and another event may try again.
            None => forget(&label),
        }
    });
    if spawned.is_err() {
        forget(&label);
    }
}

#[cfg(target_os = "linux")]
fn xid(window: &impl raw_window_handle::HasWindowHandle) -> Option<u32> {
    use raw_window_handle::RawWindowHandle;

    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::runs_by;

    #[test]
    fn the_setting_names_the_fixes_that_run() {
        assert!(runs_by(None, "focus") && runs_by(None, "idle"));
        assert!(runs_by(Some("focus,idle"), "idle") && runs_by(Some("focus, idle"), "focus"));
        assert!(runs_by(Some("focus"), "focus") && !runs_by(Some("focus"), "idle"));
        assert!(!runs_by(Some("off"), "focus") && !runs_by(Some("off"), "idle"));
        assert!(!runs_by(Some(""), "focus"));
    }
}
