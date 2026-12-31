//! The web pages over a window (`ade_host::view`): browser tabs, rendered HTML and the sign-in pages, each in a web view
//! of its own that lies over the interface's. The interface says where, in its own pixels, and hides one that something
//! of its own has to cover.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use ade_host::view::{Act, Rect, Spec};
use tauri::{AppHandle, Manager as _, WebviewWindow};

use crate::shell::host;
use crate::turns::Turns;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(not(windows))]
mod webkit;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use mac as platform;
#[cfg(target_os = "macos")]
pub use mac::store_id;
#[cfg(not(windows))]
use webkit::{Metrics, Outside, Webkit as Engine};
#[cfg(windows)]
use windows::{self as platform, Engine, Metrics, Outside};

struct Page {
    view: wry::WebView,
    window: String,
    engine: Rc<Engine>,
    bounds: Rect,
    zoom: f64,
    metrics: Option<Metrics>,
    /// The colors the page is told of: dark, light, or the app's.
    scheme: Option<bool>,
}

thread_local! {
    static PAGES: RefCell<HashMap<String, Page>> = RefCell::default();
    /// The size of the interface, 1 is the actual one.
    static SCALE: Cell<f64> = const { Cell::new(1.) };
    static DARK: Cell<bool> = const { Cell::new(false) };
}

pub fn scale() -> f64 {
    SCALE.get()
}

impl Page {
    /// Where the page lies, in the window's pixels: at the size it is told to have, which may differ from its place.
    fn place(&self) -> wry::Rect {
        let Rect { x, y, width, height } = self.bounds;
        let (width, height) = match self.metrics {
            Some(metrics) => ((metrics.width * metrics.scale - 1e-6).ceil(), (metrics.height * metrics.scale - 1e-6).ceil()),
            None => (width, height),
        };
        let scale = SCALE.get();
        wry::Rect { position: wry::dpi::LogicalPosition::new(x * scale, y * scale).into(), size: wry::dpi::LogicalSize::new(width * scale, height * scale).into() }
    }

    fn lay_out(&self) {
        // WebView2 counts what its protocol says in the page's own pixels by itself.
        #[cfg(not(windows))]
        self.engine.fit.set(self.metrics.map_or(1., |metrics| metrics.scale));
        // A page keeps the screen's pixels while the interface grows; a size it is told to have grows with its place. That
        // size is what its view's counts at the zoom, cut off: a hair less keeps a whole one whole.
        let drawn = self.metrics.map_or(1., |metrics| metrics.scale * SCALE.get());
        let zoom = self.zoom * drawn;
        said(self.view.zoom(if self.metrics.is_some() && zoom != 1. { zoom * (1. - 1e-6) } else { zoom }));
        said(self.view.set_bounds(self.place()));
    }

    fn paint(&self) {
        platform::paint(&self.view, self.scheme.unwrap_or(DARK.get()));
    }
}

fn said(result: wry::Result<()>) {
    if let Err(error) = result {
        eprintln!("ade: a web page's view: {error}");
    }
}

pub fn open(app: &AppHandle, spec: Spec, answer: &async_channel::Sender<Result<(), String>>) {
    let _ = answer.try_send(opened(app, spec));
}

fn opened(app: &AppHandle, spec: Spec) -> Result<(), String> {
    let window = app.get_webview_window(&spec.window).ok_or("The window has closed.")?;
    let Spec { label, url, bounds, hidden, profile, allows, heard, window: owner } = spec;
    let turns = Turns::new(&host(app));
    let outside = {
        let (label, turns) = (label.clone(), turns.clone());
        move |change: Outside| {
            // A call may come from the middle of another one's, so the change waits for its end.
            let label = label.clone();
            turns.spawn(async move { changed(&label, change) });
        }
    };
    let view = attach(platform::builder(profile.as_deref())?.with_visible(!hidden), &window)?;
    #[cfg(windows)]
    if let Some(profile) = &profile {
        platform::keep(profile, &view);
    }
    let engine = platform::engine(&view, allows, heard, turns, outside)?;
    let page = Page { view, window: owner, engine, bounds, zoom: 1., metrics: None, scheme: None };
    page.lay_out();
    page.paint();
    page.engine.load(&url);
    PAGES.with_borrow_mut(|pages| pages.insert(label, page));
    Ok(())
}

/// Tauri moves the window's own view into a content view of its own, which tao's handle does not name.
#[cfg(target_os = "macos")]
fn attach(builder: wry::WebViewBuilder, window: &WebviewWindow) -> Result<wry::WebView, String> {
    use wry::raw_window_handle::{AppKitWindowHandle, HandleError, HasWindowHandle, WindowHandle};
    struct Content(std::ptr::NonNull<std::ffi::c_void>);
    impl HasWindowHandle for Content {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            // SAFETY: the window's content view, which its window holds while the page is attached.
            Ok(unsafe { WindowHandle::borrow_raw(AppKitWindowHandle::new(self.0).into()) })
        }
    }
    // SAFETY: the open window's own NSWindow, on the main thread.
    let window = unsafe { window.ns_window().map_err(|error| error.to_string())?.cast::<objc2_app_kit::NSWindow>().as_ref() };
    let content = window.and_then(|window| window.contentView()).ok_or("The window has closed.")?;
    builder.build_as_child(&Content(std::ptr::NonNull::from(&*content).cast())).map_err(|error| error.to_string())
}

#[cfg(windows)]
fn attach(builder: wry::WebViewBuilder, window: &WebviewWindow) -> Result<wry::WebView, String> {
    builder.build_as_child(window).map_err(|error| error.to_string())
}

/// Lays the pages over the interface's view, so they also work on Wayland, where one window cannot lie in another.
#[cfg(target_os = "linux")]
fn attach(builder: wry::WebViewBuilder, window: &WebviewWindow) -> Result<wry::WebView, String> {
    use gtk::prelude::*;
    use wry::WebViewBuilderExtUnix as _;
    let content = window.default_vbox().map_err(|error| error.to_string())?;
    let children = content.children();
    let over = children.iter().find_map(|child| child.downcast_ref::<gtk::Overlay>()?.children().into_iter().find_map(|child| child.downcast::<gtk::Fixed>().ok()));
    let over = match over {
        Some(over) => over,
        None => {
            let own = children.last().ok_or("The window has closed.")?;
            let (overlay, over) = (gtk::Overlay::new(), gtk::Fixed::new());
            content.remove(own);
            overlay.add(own);
            overlay.add_overlay(&over);
            overlay.set_overlay_pass_through(&over, true);
            content.pack_start(&overlay, true, true, 0);
            overlay.show_all();
            over
        }
    };
    builder.build_gtk(&over).map_err(|error| error.to_string())
}

fn changed(label: &str, change: Outside) {
    PAGES.with_borrow_mut(|pages| {
        let Some(page) = pages.get_mut(label) else { return };
        match change {
            Outside::Metrics(metrics) => {
                page.metrics = metrics;
                page.lay_out();
            }
            Outside::Scheme(scheme) => {
                page.scheme = scheme;
                page.paint();
            }
        }
    });
}

/// The interface has another size.
pub fn interface(app: &AppHandle, scale: f64) {
    if SCALE.replace(scale) != scale {
        look(app);
        PAGES.with_borrow(|pages| pages.values().for_each(Page::lay_out));
    }
}

/// The interface may have turned dark or light.
pub fn look(app: &AppHandle) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let dark = app.get_webview_window("main").and_then(|window| window.theme().ok()) == Some(tauri::Theme::Dark);
        if DARK.replace(dark) != dark {
            PAGES.with_borrow(|pages| pages.values().for_each(Page::paint));
        }
    });
}

pub fn act(label: &str, act: Act) {
    if let Act::Close = act {
        // Out of the borrow first: what ends with the page may call back.
        let page = PAGES.with_borrow_mut(|pages| pages.remove(label));
        if let Some(page) = page {
            page.engine.let_go();
        }
        return;
    }
    // A page that is gone drops the answer someone waits for, which says so.
    let engine = PAGES.with_borrow_mut(|pages| {
        let page = pages.get_mut(label)?;
        match &act {
            Act::Zoom(zoom) => {
                page.zoom = *zoom;
                page.lay_out();
            }
            Act::Bounds(bounds) => {
                page.bounds = *bounds;
                page.lay_out();
            }
            Act::Visible(visible) => said(page.view.set_visible(*visible)),
            Act::Focus => said(page.view.focus()),
            _ => {}
        }
        Some(page.engine.clone())
    });
    let Some(engine) = engine else { return };
    match act {
        Act::Navigate(url) => engine.load(&url),
        Act::Back => engine.back(),
        Act::Forward => engine.forward(),
        Act::Reload => engine.reload(),
        Act::DevTools => engine.inspect(),
        Act::QuietDialogs => engine.quiet_dialogs(),
        Act::Mute(muted, answer) => drop(answer.try_send(engine.mute(muted))),
        Act::Cookies(cookies, answer) => engine.store_cookies(cookies, answer),
        Act::Call { method, params, answer } => engine.call(&method, &params, answer),
        Act::Zoom(_) | Act::Bounds(_) | Act::Visible(_) | Act::Focus | Act::Close => {}
    }
}

/// The pages over `window` go with it.
pub fn window_closed(app: &AppHandle, window: &str) {
    let gone: Vec<String> = PAGES.with_borrow(|pages| pages.iter().filter(|(_, page)| page.window == window).map(|(label, _)| label.clone()).collect());
    for label in gone {
        act(&label, Act::Close);
        host(app).view_closed(&label);
    }
}

/// Before the app ends.
pub fn settle() {
    #[cfg(target_os = "macos")]
    mac::save_all_cookies();
}

/// Deletes what a profile kept; no page is open in it any more.
pub fn forget_profile(folder: &Path) {
    platform::forget(folder);
}
