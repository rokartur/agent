//! Agent's desktop app: the window over `ade-host`.

// Goes with the last area that is not ported: until then much of what the areas share has no user yet.
#![allow(dead_code, unused_imports)]

mod a11y;
mod highlight;
mod host;
mod i18n;
mod live;
mod look;
mod pages;
mod prefs;
mod query;
mod storage;
mod textmate;
mod ui;

use std::process::exit;

use ade_core::store::Store;
use ade_host::shell::{self, PRODUCT};
use ade_host::{Refused, desktop};
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{App, TitlebarOptions, WindowDecorations, WindowOptions, point, px};

use crate::ui::workspace::Workspace;

fn main() {
    #[cfg(target_os = "macos")]
    {
        ade_core::terminal::prepare_pty();
        antialias();
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = ade_host::command(&args) {
        exit(code);
    }
    let bench = args.iter().any(|arg| arg.starts_with("--bench-"));
    let bench_home = bench.then(ade_core::fake::bench_home);
    if let Some(home) = &bench_home {
        // SAFETY: no other thread runs yet. This also keeps `agent serve`'s peer registry apart.
        unsafe { std::env::set_var("HOME", home.path()) };
    }
    let root = ade_host::root();
    let store = match ade_host::prepare(&root, &args, bench) {
        Ok(store) => Ok(store),
        Err(Refused::Elsewhere) => return,
        Err(Refused::Failed(_)) => exit(1),
        Err(Refused::Unreadable(error)) => Err(error),
    };
    let (host, requests) = shell::app();
    let app = gpui_kit::application().with_assets(ui::icons::Icons);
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
        // Linux and Windows post notifications under this identity; macOS takes the bundle's.
        cx.set_app_identity(shell::IDENTIFIER, PRODUCT);
        a11y::follow_reduced_motion(cx);
        storage::install((!bench).then_some(root.as_path()), cx);
        prefs::install(cx);
        query::install(cx);
        ui::kit::install(cx);
        host::install(host.clone(), requests, cx);
        match store {
            Ok(store) => {
                if let Err(error) = start(&host, &root, store, &args, bench, cx) {
                    eprintln!("ade: {error}");
                    exit(1);
                }
            }
            // The recovery window: it offers the backup and says what is wrong; nothing of the host runs.
            Err(error) => eprintln!("ade: {error}"),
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

fn start(host: &shell::AppHandle, root: &std::path::Path, store: Store, args: &[String], bench: bool, cx: &mut App) -> Result<(), String> {
    let language = store.settings(None).language;
    ade_host::start(host, root, store, args, bench)?;
    i18n::install(language, cx);
    i18n::tell_host(cx);
    live::install(cx);
    ui::settings::install(cx);
    host::set_menu(cx);
    open_main(cx);
    Ok(())
}

pub fn window_options() -> WindowOptions {
    WindowOptions {
        // The lights stand in the middle of the 52 px title bar, as in the web interface.
        titlebar: Some(TitlebarOptions { title: Some(PRODUCT.into()), traffic_light_position: Some(point(px(16.), px(18.))), ..TitleBar::title_bar_options() }),
        // Linux draws its own frame and buttons; macOS and Windows ignore this.
        window_decorations: Some(WindowDecorations::Client),
        ..TitleBar::window_options()
    }
}

fn open_main(cx: &mut App) {
    #[cfg(feature = "driver")]
    if let Ok(name) = std::env::var("ADE_PIECE") {
        gpui_kit::open_window(window_options(), cx, |window, cx| {
            look::install(look::Choice::default(), window, cx);
            cx.new(|_| ui::pieces::Piece::new(name))
        })
        .detach_and_log_err(cx);
        return;
    }
    gpui_kit::open_window(window_options(), cx, |window, cx| {
        look::install(look::Choice::default(), window, cx);
        host::opened("main", window, cx);
        cx.new(|cx| Workspace::new(window, cx))
    })
    .detach_and_log_err(cx);
}
