//! Agent's desktop app: the window over `ade-host`.

// No console beside the window; a debug build keeps it for what it prints.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Goes with the last area that is not ported: until then much of what the areas share has no user yet.
#![allow(dead_code, unused_imports)]

mod a11y;
mod badge;
mod bench;
mod broadcast;
mod chooser;
mod clipboard;
#[cfg(feature = "driver")]
mod e2e;
mod highlight;
mod host;
mod i18n;
mod live;
mod look;
mod pages;
mod prefs;
mod query;
mod recovery;
mod storage;
mod textmate;
mod ui;

use std::process::exit;
use std::time::Instant;

use ade_core::store::Store;
use ade_host::shell::{self, PRODUCT};
use ade_host::{Refused, desktop};
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{App, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, point, px, size};


/// On Linux through X11, also on a Wayland desktop, as the versions on Chromium were: a browser tab is an X11 window
/// inside this one, and Wayland has nothing like it.
fn application() -> gpui_kit::Application {
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty()) && std::env::var_os("GPUI_HEADLESS").is_none() {
        return gpui_kit::platform::linux(gpui_kit::WindowingModes::X11);
    }
    gpui_kit::application()
}

fn main() {
    let started = Instant::now();
    #[cfg(target_os = "macos")]
    ade_core::terminal::prepare_pty();
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = ade_host::command(&args) {
        exit(code);
    }
    let asked = bench::asked(&args);
    let bench = asked.is_some();
    let bench_home = bench.then(ade_core::fake::bench_home);
    if let Some(home) = &bench_home {
        // SAFETY: no other thread runs yet. This also keeps `agent serve`'s peer registry apart.
        unsafe { std::env::set_var("HOME", home.path()) };
    }
    let root = ade_host::root();
    #[cfg(target_os = "macos")]
    if ui::appearance::smooths(&root) {
        antialias();
    }
    let store = match ade_host::prepare(&root, &args, bench) {
        Ok(store) => Ok(store),
        Err(Refused::Elsewhere) => return,
        Err(Refused::Failed(_)) => exit(1),
        Err(Refused::Unreadable(error)) => Err(error),
    };
    let (host, requests) = shell::app();
    let app = application().with_assets(ui::icons::Icons);
    // Before `run`: a link that launches the app arrives before its window exists.
    let linked = host.clone();
    app.on_open_urls(move |urls| {
        if linked.try_state::<desktop::Desktop>().is_some() {
            desktop::deliver(&linked, &urls, std::path::Path::new("/"));
        }
    });
    let raised = host.clone();
    app.on_reopen(move |_| desktop::raise(&raised));
    app.run(move |cx| {
        gpui_kit::init(cx);
        #[cfg(target_os = "macos")]
        dock_icon();
        // Linux and Windows post notifications under this identity; macOS takes the bundle's.
        cx.set_app_identity(shell::IDENTIFIER, PRODUCT);
        ui::failure::install(cx);
        a11y::follow_reduced_motion(cx);
        storage::install((!bench).then_some(root.as_path()), cx);
        prefs::install(cx);
        ui::appearance::install(cx);
        query::install(cx);
        ui::kit::install(cx);
        host::install(host.clone(), requests, cx);
        match store {
            Ok(store) => {
                if let Err(error) = start(&host, &root, store, &args, asked, cx) {
                    eprintln!("ade: {error}");
                    exit(1);
                }
                if asked == Some(bench::Bench::Start) {
                    bench::first_frame(started, cx);
                }
            }
            Err(error) => {
                eprintln!("ade: {error}");
                recovery::open(cx);
            }
        }
    });
    drop(bench_home);
}

/// `-webkit-font-smoothing: antialiased`: glyphs keep their weight instead of being thickened. For this run alone.
#[cfg(target_os = "macos")]
fn antialias() {
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSArgumentDomain, NSMutableDictionary, NSNumber, NSString, NSUserDefaults, ns_string};
    let defaults = NSUserDefaults::standardUserDefaults();
    // SAFETY: the domain's name is a constant of Foundation, and a number is a property list value.
    unsafe {
        let domain: objc2::rc::Retained<NSMutableDictionary<NSString, AnyObject>> = NSMutableDictionary::dictionaryWithDictionary(&defaults.volatileDomainForName(NSArgumentDomain));
        domain.insert(ns_string!("AppleFontSmoothing"), &*NSNumber::new_i32(0));
        defaults.setVolatileDomain_forName(&domain, NSArgumentDomain);
    }
}

/// A bare `target/*/ade` has no bundle to take its Dock icon from; build.rs compiles Agent.app's when actool is installed.
#[cfg(target_os = "macos")]
fn dock_icon() {
    use objc2::AnyThread as _;
    use objc2_foundation::{MainThreadMarker, NSString};
    let bundled = std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"));
    let (Some(file), Some(main), false) = (option_env!("ADE_DOCK_ICON"), MainThreadMarker::new(), bundled) else { return };
    let icon = objc2_app_kit::NSImage::initWithContentsOfFile(objc2_app_kit::NSImage::alloc(), &NSString::from_str(file));
    // SAFETY: the image is a plain one of AppKit's.
    unsafe { objc2_app_kit::NSApplication::sharedApplication(main).setApplicationIconImage(icon.as_deref()) };
}

fn start(host: &shell::AppHandle, root: &std::path::Path, store: Store, args: &[String], bench: Option<bench::Bench>, cx: &mut App) -> Result<(), String> {
    let language = store.settings(None).language;
    ade_host::start(host, root, store, args, bench.is_some())?;
    i18n::install(language, cx);
    i18n::tell_host(cx);
    live::install(cx);
    ui::settings::install(cx);
    ui::appearance::follow(cx);
    ui::settings::memory::bind(cx);
    #[cfg(feature = "driver")]
    e2e::listen(cx);
    host::set_menu(cx);
    if let Some(bench) = bench.filter(|bench| *bench != bench::Bench::Start) {
        gpui_kit::open_window(window_options(cx), cx, move |window, cx| {
            look::install(ui::appearance::choice(cx), window, cx);
            host::opened("main", window, cx);
            cx.new(|cx| bench::board(bench, window, cx))
        })
        .detach_and_log_err(cx);
        return Ok(());
    }
    // The login item starts Agent for its work alone; the Dock or a second launch shows the window.
    open_main(!args.iter().any(|arg| arg == ade_host::background::stay::FLAG), cx);
    Ok(())
}

pub fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(1100.), px(780.)), cx)),
        #[cfg(target_os = "linux")]
        icon: icon(),
        // The lights stand in the middle of the 52 px title bar, as in the web interface.
        titlebar: Some(TitlebarOptions { title: Some(PRODUCT.into()), traffic_light_position: Some(point(px(16.), px(18.))), ..TitleBar::title_bar_options() }),
        // Linux draws its own frame and buttons; macOS and Windows ignore this.
        window_decorations: Some(WindowDecorations::Client),
        ..TitleBar::window_options()
    }
}

/// The picture X11 shows for the window; Wayland takes the desktop entry's, macOS the bundle's, Windows the program's.
#[cfg(target_os = "linux")]
fn icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    static ICON: std::sync::LazyLock<Option<std::sync::Arc<image::RgbaImage>>> =
        std::sync::LazyLock::new(|| image::load_from_memory(include_bytes!("../Icon/export/window-256.png")).ok().map(|icon| std::sync::Arc::new(icon.into_rgba8())));
    ICON.clone()
}

fn open_main(show: bool, cx: &mut App) {
    #[cfg(feature = "driver")]
    if let Ok(name) = std::env::var("ADE_PIECE") {
        gpui_kit::open_window(window_options(cx), cx, |window, cx| {
            look::install(look::Choice::default(), window, cx);
            cx.new(|_| ui::pieces::Piece::new(name))
        })
        .detach_and_log_err(cx);
        return;
    }
    let options = WindowOptions { show, focus: show, ..window_options(cx) };
    gpui_kit::open_window(options, cx, |window, cx| {
        look::install(ui::appearance::choice(cx), window, cx);
        host::opened("main", window, cx);
        cx.new(|cx| ui::onboarding::FirstRun::new(window, cx))
    })
    .detach_and_log_err(cx);
}
