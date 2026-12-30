//! The web pages over a window (`ade_host::view`): browser tabs, rendered HTML and the sign-in pages, each in the
//! system's own web view.
//!
//! The host says where a page is (`Act::Bounds`), which is what a page nobody sees goes by. Whatever shows one also
//! puts `Page::view` in its layout, so the page moves with it and has the window's keyboard.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use ade_host::view::{Act, Rect, Spec};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Entity, Focusable as _, Global, Subscription};
use gpui_webview::WebView;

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
#[cfg(not(windows))]
use webkit::{Metrics, Outside, Webkit as Engine};
#[cfg(windows)]
use windows::{self as platform, Engine, Metrics, Outside};

struct Page {
    view: Entity<WebView>,
    window: AnyWindowHandle,
    engine: Rc<Engine>,
    bounds: Rect,
    zoom: f64,
    metrics: Option<Metrics>,
    /// The colors the page is told of: dark, light, or the app's.
    scheme: Option<bool>,
    /// A view has it in its layout, which places it.
    shown: bool,
}

#[derive(Default)]
struct Pages {
    open: HashMap<String, Page>,
    _look: Option<Subscription>,
}

impl Global for Pages {}

fn rect(bounds: Rect) -> wry::Rect {
    wry::Rect { position: wry::dpi::LogicalPosition::new(bounds.x, bounds.y).into(), size: wry::dpi::LogicalSize::new(bounds.width, bounds.height).into() }
}

impl Page {
    /// Where the page lies: at the size it is told to have, which may differ from its place.
    fn bounds(&self) -> Rect {
        match self.metrics {
            Some(metrics) => Rect { width: (metrics.width * metrics.scale - 1e-6).ceil(), height: (metrics.height * metrics.scale - 1e-6).ceil(), ..self.bounds },
            None => self.bounds,
        }
    }

    fn lay_out(&self, cx: &App) {
        // WebView2 counts what its protocol says in the page's own pixels by itself.
        #[cfg(not(windows))]
        self.engine.fit.set(self.metrics.map_or(1., |metrics| metrics.scale));
        // The page's own size is what its view's counts at the zoom, cut off: a hair less keeps a whole one whole.
        let zoom = self.zoom * self.drawn(cx);
        said(self.view.read(cx).set_zoom(told(if self.metrics.is_some() && zoom != 1. { zoom * (1. - 1e-6) } else { zoom }, cx)));
        if !self.shown {
            said(self.view.read(cx).set_bounds(rect(self.bounds())));
        }
    }

    /// How much larger than laid out the page is drawn, its zoom aside. Its pixels stay the screen's while the interface
    /// grows; a size it is told to have grows with its place.
    fn drawn(&self, cx: &App) -> f64 {
        self.metrics.map_or(1., |metrics| metrics.scale * f64::from(crate::look::scale(cx)))
    }

    fn paint(&self, cx: &App) {
        let dark = self.scheme.unwrap_or(crate::look::look(cx).dark);
        said(self.view.read(cx).set_theme(if dark { wry::Theme::Dark } else { wry::Theme::Light }));
    }
}

/// `zoom` as a web view is told it: on Linux GPUI's own adds the size of the interface.
fn told(zoom: f64, cx: &App) -> f64 {
    if cfg!(target_os = "linux") { zoom / f64::from(crate::look::scale(cx)) } else { zoom }
}

fn said(result: wry::Result<()>) {
    if let Err(error) = result {
        eprintln!("ade: a web page's view: {error}");
    }
}

pub fn open(spec: Spec, answer: async_channel::Sender<Result<(), String>>, cx: &mut App) {
    let _ = answer.try_send(opened(spec, cx));
}

fn opened(spec: Spec, cx: &mut App) -> Result<(), String> {
    let window = crate::host::window(&spec.window, cx).ok_or("The window has closed.")?;
    if cx.default_global::<Pages>()._look.is_none() {
        let look = cx.observe_global::<crate::look::Look>(|cx| {
            for page in cx.global::<Pages>().open.values() {
                page.lay_out(cx);
                page.paint(cx);
            }
        });
        cx.global_mut::<Pages>()._look = Some(look);
    }
    let Spec { label, url, bounds, hidden, profile, allows, heard, .. } = spec;
    let builder = platform::builder(profile.as_deref())?.with_bounds(rect(bounds)).with_visible(!hidden);
    let made = window.update(cx, |_, window, cx| WebView::build(builder, window, cx).map(|view| cx.new(|_| view)));
    let view = made.map_err(|error| error.to_string())?.map_err(|error| error.to_string())?;
    let outside = {
        let (label, cx) = (label.clone(), RefCell::new(cx.to_async()));
        move |change: Outside| {
            // A call may come from the middle of an update, so the change waits for its end.
            let label = label.clone();
            cx.borrow().spawn(async move |cx| cx.update(|cx| changed(&label, change, cx))).detach();
        }
    };
    #[cfg(windows)]
    if let Some(profile) = &profile {
        platform::keep(profile, view.read(cx).raw());
    }
    let engine = platform::engine(view.read(cx).raw(), allows, heard, cx.to_async(), outside)?;
    let page = Page { view, window, engine, bounds, zoom: 1., metrics: None, scheme: None, shown: false };
    if hidden {
        said(page.view.read(cx).set_visible(false));
    }
    page.lay_out(cx);
    page.paint(cx);
    page.engine.load(&url);
    cx.global_mut::<Pages>().open.insert(label, page);
    // Whoever shows the page waits for its view.
    cx.refresh_windows();
    Ok(())
}

fn changed(label: &str, change: Outside, cx: &mut App) {
    let Some(page) = cx.default_global::<Pages>().open.get_mut(label) else { return };
    match change {
        Outside::Metrics(metrics) => page.metrics = metrics,
        Outside::Scheme(scheme) => page.scheme = scheme,
    }
    let page = &cx.global::<Pages>().open[label];
    match change {
        Outside::Metrics(_) => page.lay_out(cx),
        Outside::Scheme(_) => page.paint(cx),
    }
    cx.refresh_windows();
}

/// The web view of the page `label`, for the element it lies in.
pub fn view(label: &str, cx: &App) -> Option<Entity<WebView>> {
    cx.try_global::<Pages>()?.open.get(label).map(|page| page.view.clone())
}

/// Holds `view`, a page the interface shows as a part of itself, and draws it as large as the interface.
pub fn part(view: WebView, cx: &mut App) -> Entity<WebView> {
    cx.new(|cx| {
        let as_drawn = |cx: &App| told(crate::look::scale(cx).into(), cx);
        let mut drawn = as_drawn(cx);
        if drawn != 1. {
            said(view.set_zoom(drawn));
        }
        cx.observe_global::<crate::look::Look>(move |view: &mut WebView, cx| {
            let now = as_drawn(cx);
            if std::mem::replace(&mut drawn, now) != now {
                said(view.set_zoom(now));
            }
        })
        .detach();
        view
    })
}

/// Hides a drawn `part` while a menu is open that it would show through: on Windows its view draws above all the window
/// draws. A dialog may be what the page stands in, so it hides nothing.
pub fn step_aside(view: &Entity<WebView>, window: &gpui_kit::Window, cx: &App) {
    let shows = !(cfg!(windows) && crate::ui::kit::overlay::any_open(window, cx));
    let view = view.read(cx);
    if view.visible() != shows {
        said(view.set_visible(shows));
    }
}

/// A view takes the page into its layout, or lets go of it. A page let go of leaves the window's sight at once: the host
/// hides it only after what it does for the page now.
pub fn show(label: &str, shown: bool, cx: &mut App) {
    let Some(page) = cx.default_global::<Pages>().open.get_mut(label) else { return };
    if std::mem::replace(&mut page.shown, shown) != shown && !shown {
        let page = &cx.global::<Pages>().open[label];
        said(page.view.read(cx).set_bounds(rect(Rect { x: AWAY, ..page.bounds() })));
    }
}

/// Left of every screen: a page there still draws.
const AWAY: f64 = -10_000.;

/// A page of the app's own that works out of sight, `html` with what it posts sent to `said`: the encoder of a tab's
/// recording. It ends with its view.
pub fn helper(html: &str, said: async_channel::Sender<String>, window: &mut gpui_kit::Window, cx: &mut App) -> Result<Entity<WebView>, String> {
    let away = Rect { x: AWAY, y: 0., width: 64., height: 64. };
    let builder = platform::builder(None)?.with_html(html).with_bounds(rect(away)).with_ipc_handler(move |request| {
        let _ = said.try_send(request.into_body());
    });
    let view = WebView::build(builder, window, cx).map_err(|error| error.to_string())?;
    self::said(view.set_bounds(rect(away)));
    Ok(cx.new(|_| view))
}

pub fn act(label: &str, act: Act, cx: &mut App) {
    if let Act::Close = act {
        // Its view goes with the last hold on it, which the engine's delegate must not outlive.
        if let Some(page) = cx.default_global::<Pages>().open.remove(label) {
            page.engine.let_go();
        }
        return cx.refresh_windows();
    }
    // A page that is gone drops the answer someone waits for, which says so.
    let Some(page) = cx.default_global::<Pages>().open.get_mut(label) else { return };
    match act {
        Act::Zoom(zoom) => page.zoom = zoom,
        Act::Bounds(bounds) => page.bounds = bounds,
        _ => {}
    }
    let page = &cx.global::<Pages>().open[label];
    match act {
        Act::Navigate(url) => page.engine.load(&url),
        Act::Back => page.engine.back(),
        Act::Forward => page.engine.forward(),
        Act::Reload => page.engine.reload(),
        Act::Zoom(_) | Act::Bounds(_) => page.lay_out(cx),
        Act::Visible(visible) => {
            if page.view.read(cx).visible() != visible {
                said(page.view.read(cx).set_visible(visible));
                // What shows it places it again in its next frame.
                cx.refresh_windows();
            }
        }
        Act::Focus => {
            let (view, window) = (page.view.clone(), page.window);
            let _ = window.update(cx, |_, window, cx| {
                window.focus(&view.focus_handle(cx), cx);
                said(view.read(cx).focus());
            });
        }
        Act::DevTools => page.engine.inspect(),
        Act::QuietDialogs => page.engine.quiet_dialogs(),
        Act::Mute(muted, answer) => drop(answer.try_send(page.engine.mute(muted))),
        Act::Cookies(cookies, answer) => page.engine.store_cookies(cookies, answer),
        Act::Call { method, params, answer } => {
            let engine = page.engine.clone();
            engine.call(&method, &params, answer);
        }
        Act::Close => {}
    }
}

/// The pages that are open, each with its address, whether it shows and what its engine says: for the end to end tests.
#[cfg(feature = "driver")]
pub fn list(cx: &App) -> Vec<serde_json::Value> {
    let pages = cx.try_global::<Pages>().into_iter().flat_map(|pages| &pages.open);
    pages
        .map(|(label, page)| {
            let view = page.view.read(cx);
            let drawn = page.drawn(cx);
            #[cfg(not(windows))]
            let ((process, inspected), zoom) = (page.engine.facts(), page.engine.zoom());
            let url = view.raw().url().unwrap_or_default();
            #[cfg(windows)]
            let (process, inspected, zoom) = (0, platform::inspected(&url), page.zoom * drawn);
            serde_json::json!({
                "label": label,
                "url": url,
                "shown": page.shown && view.visible(),
                "process": process,
                "inspected": inspected,
                // As it is drawn, less what makes it fit its place.
                "zoom": zoom / drawn,
            })
        })
        .collect()
}

/// What drives the page `label`: for the end to end tests.
#[cfg(feature = "driver")]
pub fn engine(label: &str, cx: &App) -> Option<Rc<Engine>> {
    Some(cx.try_global::<Pages>()?.open.get(label)?.engine.clone())
}

#[cfg(all(feature = "driver", not(target_os = "macos")))]
pub use platform::{click, wheel};

#[cfg(all(feature = "driver", target_os = "linux"))]
pub use linux::answers;

#[cfg(target_os = "linux")]
pub use linux::start_gtk;

/// Deletes what a profile kept; no page is open in it any more.
pub fn forget_profile(folder: &Path) {
    platform::forget(folder);
}
