//! The desktop shell around the page, after T3 Code's `apps/desktop` at 3f4e5a2: the application menu and its
//! actions, zoom, "Paste as Text", `agent://` links, `agent app [path]`, the custom frontend and the `agent` command
//! row. `plans/ade-t3-evidence/desktop.md` holds the contract `main.rs`, the page and `cli/` follow.
//!
//! The page takes part in most of it, so nearly everything here either tells the page (an event) or is asked by it (a
//! command). What the page cannot be trusted with stays here: which frontend is trusted, what a socket may ask.

mod cli_command;
mod control;
pub use control::{auth_cli, link_cli, owner_tool, workflow_cli};
mod frontend;
mod hosts;
mod http;
mod keyboard;
mod links;
mod menu;
mod paste;
#[cfg(any(not(target_os = "macos"), test))]
mod scheme;
#[cfg(any(target_os = "macos", test))]
mod trackpad;

#[cfg(target_os = "linux")]
pub use scheme::WINDOW_CLASS;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, Webview, Window};
use tauri_runtime_cef::cef::ImplBrowser;

use crate::os::{self, Opened};
use cli_command::CliCommandState;
use control::{ControlReply, ControlRequest};
use frontend::{Candidate, Frontend, FrontendState, Selection};
use menu::{Action, Platform};
use paste::Edit;

/// A menu item the page takes part in was clicked.
const MENU_EVENT: &str = "desktop-menu";
/// `agent://` links wait to be taken.
const LINKS_EVENT: &str = "desktop-links";
/// `agent app` asks for a folder.
const CONTROL_EVENT: &str = "desktop-control";
/// The custom frontend's state changed.
const FRONTEND_EVENT: &str = "desktop-frontend";
/// Something a menu item did failed; the page shows it.
const NOTICE_EVENT: &str = "desktop-notice";

/// Chromium's zoom: the size is 1.2 to the power of the level, and T3 Code moves half a level per step.
const ZOOM_BASE: f64 = 1.2;
const ZOOM_STEP: f64 = 0.5;
/// Chromium shows no less than 25% and no more than 500%; these are the whole steps inside that.
const ZOOM_MIN: f64 = -7.5;
const ZOOM_MAX: f64 = 8.5;
/// How long the page has to take a reload from the menu (`reload-held`) before it goes ahead without the page.
const RELOAD_GRACE: Duration = Duration::from_millis(1500);
/// How long the page has to take a "Paste as Text" from the menu before the paste happens without it.
const PASTE_GRACE: Duration = Duration::from_millis(400);
/// How long after a key pressed with Command an item of the menu bar that fires is taken to be that key's doing: the
/// time a page may take to leave the key alone. Nobody clicks an item of the menu that soon after a key.
#[cfg(target_os = "macos")]
const KEY_TO_MENU: Duration = Duration::from_secs(1);
/// Whether the app's own windows open developer tools. The `devtools` feature compiles them into every build for the
/// browser tab's pages, so each window of the app is made without them outside a debug build.
pub(crate) const DEVTOOLS: bool = cfg!(debug_assertions);

/// What only the end-to-end harness may set. It counts in the harness's own mode alone, a launch with
/// `--remote-debugging-port=` that `main` opens to CDP; any other launch ignores these variables.
#[derive(Debug, Default, PartialEq)]
struct Harness {
    /// `ADE_DESKTOP_FAKE_PLATFORM`: the platform the page is told, so the tests can drive another platform's paths.
    platform: Option<Platform>,
    /// `ADE_DESKTOP_FAKE_PRIMARY_PASTE`: `on` or `off`, in place of the desktop's setting.
    primary_paste: Option<bool>,
    /// `ADE_DESKTOP_FAKE_PASTE=count`: "Paste as Text" is counted and not carried out, so no test reads the desktop's
    /// clipboard; the test hands the page its own paste.
    counted_paste: bool,
    /// `ADE_DESKTOP_FAKE_CLI`: a file to stand for the CLI bundled with the app.
    #[cfg(unix)]
    cli: Option<PathBuf>,
    /// The harness's own mode, and its argument.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    port: Option<String>,
    /// `ADE_DESKTOP_REGISTER_LINKS=on`: `agent://` links are registered as a user's launch does, for the test's own user.
    /// A link then starts the app in the harness's mode too.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    register_links: bool,
}

fn harness(args: impl IntoIterator<Item = String>, var: impl Fn(&str) -> Option<String>) -> Harness {
    let Some(port) = args.into_iter().find(|arg| arg.strip_prefix("--remote-debugging-port=").is_some_and(|port| port.parse::<u16>().is_ok())) else {
        return Harness::default();
    };
    Harness {
        platform: var("ADE_DESKTOP_FAKE_PLATFORM").and_then(|name| Platform::named(&name)),
        primary_paste: var("ADE_DESKTOP_FAKE_PRIMARY_PASTE").and_then(|value| match value.as_str() {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        }),
        counted_paste: var("ADE_DESKTOP_FAKE_PASTE").is_some_and(|value| value == "count"),
        #[cfg(unix)]
        cli: var("ADE_DESKTOP_FAKE_CLI").filter(|path| !path.is_empty()).map(PathBuf::from),
        port: Some(port),
        register_links: var("ADE_DESKTOP_REGISTER_LINKS").is_some_and(|value| value == "on"),
    }
}

/// The arguments a link's start gets before the link, or None where this launch leaves the system's links alone: a test
/// that did not ask, and a developer's build, which would take the links from the installed app.
#[cfg(any(not(target_os = "macos"), test))]
fn link_args(harness: &Harness, debug: bool) -> Option<Vec<String>> {
    match &harness.port {
        Some(port) => harness.register_links.then(|| vec![port.clone()]),
        None => (!debug).then(Vec::new),
    }
}

/// Where the app runs, read once at launch.
pub struct Env {
    /// The app's store, `<home>/.agents/app`.
    root: PathBuf,
    home: PathBuf,
    temp: PathBuf,
    harness: Harness,
}

impl Env {
    pub fn detect(root: &Path) -> Env {
        Env { root: root.to_path_buf(), home: std::env::home_dir().unwrap_or_default(), temp: std::env::temp_dir(), harness: harness(std::env::args().skip(1), |name| std::env::var(name).ok()) }
    }
}

/// What this module keeps between launches, in `<store>/desktop.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    zoom: f64,
    #[serde(default)]
    frontend: Option<Selection>,
}

struct Settings {
    path: PathBuf,
    /// As on disk: a change that cannot be written is not kept here either.
    saved: Mutex<Saved>,
}

impl Settings {
    fn open(path: PathBuf) -> Settings {
        let saved = ade_core::store::read_json::<Saved>(&path).unwrap_or_else(|error| {
            eprintln!("ade: {error}. Zoom and the custom frontend start at their defaults; the file is left as it is.");
            None
        });
        let saved = saved.unwrap_or_default();
        Settings { path, saved: Mutex::new(Saved { zoom: saved.zoom.clamp(ZOOM_MIN, ZOOM_MAX), ..saved }) }
    }

    fn update(&self, change: impl FnOnce(&mut Saved)) -> Result<(), String> {
        let mut saved = self.saved.lock().unwrap();
        let mut next = saved.clone();
        change(&mut next);
        if next != *saved {
            ade_core::store::write_json(&self.path, &serde_json::to_value(&next).map_err(|error| error.to_string())?)?;
            *saved = next;
        }
        Ok(())
    }
}

/// What the page was asked to do first, and has not answered yet.
#[derive(Default)]
struct Asked {
    next: u64,
    reload: Option<u64>,
    paste: Option<u64>,
}

pub struct Desktop {
    env: Env,
    /// A bench runs on a store of its own and wants neither a socket nor someone's frontend.
    bench: bool,
    settings: Arc<Settings>,
    /// The zoom level the windows show, which is the saved one unless a save failed.
    zoom: Mutex<f64>,
    handle: Arc<OnceLock<AppHandle>>,
    links: links::Links,
    broker: Arc<control::Broker>,
    control: Mutex<Option<control::Server>>,
    frontend: Frontend,
    primary_paste: paste::PrimaryPaste,
    /// Off macOS the menu is no menu bar: a lone Alt tap pops it up.
    #[cfg(not(target_os = "macos"))]
    menu: Mutex<Option<menu::Menu>>,
    menu_rows: Mutex<Vec<String>>,
    menu_locale: Mutex<String>,
    menu_popups: AtomicU32,
    text_pastes: AtomicU32,
    tab_text_pastes: AtomicU32,
    asked: Mutex<Asked>,
}

impl Desktop {
    /// `args` and `cwd` are this launch's: its links wait for the page.
    pub fn new(env: Env, args: &[String], cwd: &Path) -> Desktop {
        let settings = Arc::new(Settings::open(env.root.join("desktop.json")));
        let handle = Arc::new(OnceLock::<AppHandle>::new());
        let save = {
            let settings = settings.clone();
            move |selection: Option<&Selection>| settings.update(|saved| saved.frontend = selection.cloned())
        };
        let changed = {
            let handle = handle.clone();
            move |state: &FrontendState| {
                if let Some(app) = handle.get() {
                    frontend_changed(app, state);
                }
            }
        };
        let saved = settings.saved.lock().unwrap().clone();
        Desktop {
            bench: args.iter().any(|arg| arg.starts_with("--bench-")),
            zoom: Mutex::new(saved.zoom),
            handle,
            links: links::Links::new(links::asked(args, cwd).links),
            broker: Arc::default(),
            control: Mutex::new(None),
            frontend: Frontend::new(saved.frontend, Box::new(save), Box::new(changed)),
            primary_paste: paste::PrimaryPaste::detect(env.harness.primary_paste),
            #[cfg(not(target_os = "macos"))]
            menu: Mutex::new(None),
            menu_rows: Mutex::default(),
            menu_locale: Mutex::new("en".into()),
            menu_popups: AtomicU32::new(0),
            text_pastes: AtomicU32::new(0),
            tab_text_pastes: AtomicU32::new(0),
            asked: Mutex::default(),
            settings,
            env,
        }
    }
}

/// The folders a launch names, for the window to open as projects; its links are the page's to take from here.
pub fn projects(args: &[String], cwd: &Path) -> Vec<Opened> {
    links::asked(args, cwd).folders.into_iter().map(|dir| Opened::Project { dir }).collect()
}

/// A later launch, or the OS, hands the app links and folders: they are queued and the window comes to the front.
pub fn deliver(app: &AppHandle, args: &[String], cwd: &Path) {
    let asked = links::asked(args, cwd);
    let links = !asked.links.is_empty();
    app.state::<Desktop>().links.push(asked.links);
    os::deliver(app, asked.folders.into_iter().map(|dir| Opened::Project { dir }).collect());
    // The login item of an Agent that already runs has nothing to show.
    if !args.iter().any(|arg| arg == crate::background::stay::FLAG) {
        raise(app);
    }
    if links {
        let _ = app.emit_to("main", LINKS_EVENT, ());
    }
}

/// Brings the main window to the front. By the window, not by its "webview window": with a browser tab open the
/// window holds a second web view, and Tauri then has no webview window of that name.
pub fn raise(app: &AppHandle) {
    if let Some(window) = app.get_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Installs the menu and starts what runs beside the window. Called once, from `setup`.
pub fn start(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    let _ = desktop.handle.set(app.clone());
    install_menu(app);
    #[cfg(target_os = "macos")]
    keyboard::watch();
    #[cfg(target_os = "macos")]
    trackpad::watch(app);
    if desktop.bench {
        return;
    }
    // Off this thread: Linux runs two tools for it.
    #[cfg(not(target_os = "macos"))]
    if let Some(args) = link_args(&desktop.env.harness, cfg!(debug_assertions)) {
        let _ = std::thread::Builder::new().name("ade-link-scheme".into()).spawn(move || {
            if let Err(error) = crate::background::stay::program().and_then(|program| scheme::register(&program, &args)) {
                eprintln!("ade: {error}");
            }
        });
    }
    let announce = {
        let app = app.clone();
        Arc::new(move || {
            raise(&app);
            let _ = app.emit_to("main", CONTROL_EVENT, ());
        })
    };
    #[cfg(unix)]
    desktop.broker.attach_owner(app.clone());
    let user = control::user_id();
    match control::Server::start(control::address(&desktop.env.root, &desktop.env.temp, user), user, desktop.broker.clone(), announce) {
        Ok(server) => *desktop.control.lock().unwrap() = Some(server),
        Err(error) => eprintln!("ade: {error}. `agent app` cannot reach this window until Agent starts again."),
    }
    // A saved development server is asked who it is before it is used, which may take seconds.
    let frontend = desktop.frontend.clone();
    if let Err(error) = std::thread::Builder::new().name("ade-frontend-start".into()).spawn(move || frontend.start()) {
        eprintln!("ade: the saved frontend was not opened: {error}. The bundled frontend is in use.");
    }
}

/// The app exits: waiting `agent app` commands hear it, and the socket and the frontend's server go away.
pub fn stop(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    desktop.broker.close();
    desktop.control.lock().unwrap().take();
    desktop.frontend.stop();
}

/// One of the menu's items fired: by a click, or on macOS by its accelerator.
pub fn menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    let Some(action) = Action::from_menu_id(event.id().as_ref()) else { return };
    #[cfg(target_os = "macos")]
    if let Some(page) = focused_page(app).filter(|_| keyboard::acts_on_a_page(action)) {
        return from_menu_bar(app, action, &page);
    }
    act(app, action);
}

/// Does what the menu item for `action` does and tells the page when that failed.
fn act(app: &AppHandle, action: Action) {
    if let Err(message) = perform(app, action, None) {
        notice(app, message);
    }
}

/// An item of the menu bar that acts on a page fired while `page`'s window has the keyboard. A browser tab's page in
/// that window may be the one that has it, and only the main thread's view of the window tells: see `keyboard`.
#[cfg(target_os = "macos")]
fn from_menu_bar(app: &AppHandle, action: Action, page: &Webview) {
    let by_key = keyboard::command_key_pressed_within(KEY_TO_MENU);
    let (handle, window) = (app.clone(), page.window());
    let asked = page.with_webview(move |webview| {
        let owner = webview.downcast_ref::<tauri_runtime_cef::Webview>().map_or(keyboard::Owner::Nowhere, |view| keyboard::owner(&view.browser()));
        // Not from inside this callback: what an item does asks the runtime that is running it.
        let decided = std::thread::Builder::new().name("ade-menu-bar".into()).spawn(move || match keyboard::from_menu_bar(action, owner, by_key) {
            keyboard::FromMenuBar::Act => act(&handle, action),
            keyboard::FromMenuBar::PasteInTab => paste_in_tab(&handle, &window),
            keyboard::FromMenuBar::Nothing => {}
        });
        if let Err(error) = decided {
            eprintln!("ade: {error}");
        }
    });
    if asked.is_err() {
        act(app, action);
    }
}

/// "Paste as Text" while a browser tab's page has the keyboard: the paste goes into that page, as T3 Code's
/// accelerator pastes into the focused web contents. No page of the app is asked, since none has the caret.
#[cfg(target_os = "macos")]
fn paste_in_tab(app: &AppHandle, window: &Window) {
    for tab in window.webviews().into_iter().filter(|webview| !is_app_page(webview.label())) {
        let handle = app.clone();
        let _ = tab.with_webview(move |webview| {
            let Some(view) = webview.downcast_ref::<tauri_runtime_cef::Webview>() else { return };
            let browser = view.browser();
            if keyboard::owner(&browser) != keyboard::Owner::Page {
                return;
            }
            let desktop = handle.state::<Desktop>();
            desktop.tab_text_pastes.fetch_add(1, Ordering::Relaxed);
            if !desktop.env.harness.counted_paste {
                paste::in_browser(&browser, Edit::PasteAndMatchStyle);
            }
        });
    }
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct MenuRequest {
    action: Action,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct Notice {
    message: String,
}

fn notice(app: &AppHandle, message: String) {
    eprintln!("ade: {message}");
    let _ = app.emit_to("main", NOTICE_EVENT, Notice { message });
}

/// Whether a web view shows the app's own page: the main window's or that of a tab popped out of it. A browser tab's
/// page is one more web view of the same window (`preview-<window>-<id>`), and Tauri then no longer has a "webview
/// window" to hand out for it, so nothing here asks for one.
pub(crate) fn is_app_page(label: &str) -> bool {
    label == "main" || label.starts_with("pop-")
}

fn app_pages(app: &AppHandle) -> Vec<Webview> {
    app.webviews().into_iter().filter(|(label, _)| is_app_page(label)).map(|(_, page)| page).collect()
}

fn main_page(app: &AppHandle) -> Result<Webview, String> {
    app.get_webview("main").ok_or_else(|| "The main window is closed, so there is nothing to act on.".to_string())
}

/// The app's page in the window that has the keyboard.
fn focused_page(app: &AppHandle) -> Option<Webview> {
    app_pages(app).into_iter().find(|page| page.window().is_focused().unwrap_or(false))
}

fn frontend_changed(app: &AppHandle, state: &FrontendState) {
    let _ = app.emit_to("main", FRONTEND_EVENT, state.clone());
    // The View menu names the saved frontend. Not from here: this runs under the frontend's own switch.
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || install_menu(&handle));
}

/// `text` in the window's language, for what the system shows on the app's behalf.
#[cfg(windows)]
pub fn translated(app: &AppHandle, text: &str) -> String {
    menu::translated(&app.state::<Desktop>().menu_locale.lock().unwrap(), text)
}

/// Builds the menu for the frontend as it is now and puts it in place: the menu bar on macOS, the Alt-tap popup
/// elsewhere, where the window's title bar is the page's and there is no menu bar.
fn install_menu(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    let frontend = desktop.frontend.state();
    let name = app.config().product_name.clone().unwrap_or_else(|| "Agent".into());
    let shown = menu::Shown { app: &name, frontend: frontend.saved.as_ref().map(|saved| (saved.label(), frontend.url.is_some())), devtools: DEVTOOLS, development: tauri::is_dev() };
    if let Err(error) = apply_menu(app, &desktop, &shown) {
        eprintln!("ade: the application menu was not built: {error}. The previous menu, if any, stays.");
    }
}

fn apply_menu(app: &AppHandle, desktop: &Desktop, shown: &menu::Shown<'_>) -> tauri::Result<()> {
    let locale = desktop.menu_locale.lock().unwrap().clone();
    let built = menu::build(app, &menu::template(Platform::current(), shown), &locale, shown.app)?;
    let rows = menu::rows(&built);
    #[cfg(target_os = "macos")]
    app.set_menu(built)?;
    #[cfg(not(target_os = "macos"))]
    {
        *desktop.menu.lock().unwrap() = Some(built);
    }
    *desktop.menu_rows.lock().unwrap() = rows;
    Ok(())
}

/// Tells `window`'s page that a menu item it takes part in was clicked.
fn ask(app: &AppHandle, window: &str, action: Action) -> Result<(), String> {
    app.emit_to(window, MENU_EVENT, MenuRequest { action }).map_err(|error| format!("The window did not get the menu's request: {error}. Nothing was changed."))
}

fn reload(app: &AppHandle, ignore_cache: bool) -> Result<(), String> {
    let main = main_page(app)?;
    let reloaded = if ignore_cache {
        main.with_webview(|webview| {
            if let Some(view) = webview.downcast_ref::<tauri_runtime_cef::Webview>() {
                view.browser().reload_ignore_cache();
            }
        })
    } else {
        main.reload()
    };
    reloaded.map_err(|error| format!("The window did not reload: {error}. It is as it was."))
}

/// Runs `fallback` after `grace` unless the page answered the request `taken` reads by then.
fn unless_answered(app: &AppHandle, grace: Duration, taken: fn(&mut Asked) -> &mut Option<u64>, fallback: impl FnOnce(&AppHandle) + Send + 'static) {
    let token = {
        let desktop = app.state::<Desktop>();
        let mut asked = desktop.asked.lock().unwrap();
        asked.next += 1;
        let token = asked.next;
        *taken(&mut asked) = Some(token);
        token
    };
    let app = app.clone();
    let waiting = std::thread::Builder::new().name("ade-menu-grace".into()).spawn(move || {
        std::thread::sleep(grace);
        let unanswered = {
            let desktop = app.state::<Desktop>();
            let mut asked = desktop.asked.lock().unwrap();
            let pending = taken(&mut asked);
            let unanswered = *pending == Some(token);
            if unanswered {
                *pending = None;
            }
            unanswered
        };
        if unanswered {
            fallback(&app);
        }
    });
    if let Err(error) = waiting {
        eprintln!("ade: {error}");
    }
}

fn zoom(app: &AppHandle, change: impl FnOnce(f64) -> f64) -> Result<(), String> {
    let desktop = app.state::<Desktop>();
    let level = {
        let mut level = desktop.zoom.lock().unwrap();
        *level = change(*level).clamp(ZOOM_MIN, ZOOM_MAX);
        *level
    };
    // The main window and the tabs popped out of it; a browser tab's page keeps its own size.
    for page in app_pages(app) {
        let _ = page.set_zoom(ZOOM_BASE.powf(level));
    }
    desktop.settings.update(|saved| saved.zoom = level).map_err(|error| format!("The size changed for this run but could not be saved, so the next launch starts at the previous size. {error}"))
}

#[cfg(debug_assertions)]
fn devtools(app: &AppHandle, close_only: bool) -> Result<(), String> {
    if close_only {
        // T3 Code closes the developer tools that have the keyboard. Here they are a window of Chromium's own, so:
        // no window of the app has the keyboard, and some window's tools are open.
        let pages = app_pages(app);
        if !pages.iter().any(|page| page.window().is_focused().unwrap_or(false)) {
            pages.iter().filter(|page| page.is_devtools_open()).for_each(Webview::close_devtools);
        }
        return Ok(());
    }
    let main = main_page(app)?;
    if main.is_devtools_open() {
        main.close_devtools()
    } else {
        main.open_devtools()
    }
    Ok(())
}

#[cfg(not(debug_assertions))]
fn devtools(_: &AppHandle, _: bool) -> Result<(), String> {
    Err("Developer tools are not part of this build of Agent.".into())
}

/// The paste behind "Paste as Text": the clipboard's plain text into whatever has the keyboard in `page`.
fn paste_text(desktop: &Desktop, page: &Webview) -> Result<(), String> {
    desktop.text_pastes.fetch_add(1, Ordering::Relaxed);
    if desktop.env.harness.counted_paste {
        return Ok(());
    }
    paste::edit(page, Edit::PasteAndMatchStyle)
}

/// A menu click bypasses keyboard confirmation but still flushes drafts and layout.
fn quit(app: &AppHandle) -> Result<(), String> {
    if app.get_webview("main").is_some() {
        if !app.state::<Mutex<ade_core::store::Store>>().lock().unwrap().running().is_empty() {
            // Hidden in the background it would ask where nobody looks.
            raise(app);
        }
        return app.emit_to("main", "quit-menu", ()).map_err(|error| format!("Agent did not quit: {error}"));
    }
    crate::window::exiting();
    app.exit(0);
    Ok(())
}

fn restore_failed(desktop: &Desktop) -> String {
    format!(
        "The window is back on the bundled frontend, but the choice could not be removed from {}, so the custom frontend loads again at the next launch. Check that the file is writable, then restore the bundled frontend again.",
        desktop.settings.path.display()
    )
}

/// Does what the menu item for `action` does. `invoking` is the page that asked; the menu itself acts on the app's
/// page in the window that has the keyboard.
fn perform(app: &AppHandle, action: Action, invoking: Option<&Webview>) -> Result<(), String> {
    let desktop = app.state::<Desktop>();
    let focused = || invoking.cloned().or_else(|| focused_page(app));
    let in_focused = |command: Edit| focused().map_or(Ok(()), |page| paste::edit(&page, command));
    fn failed(what: &'static str) -> impl Fn(tauri::Error) -> String {
        move |error| format!("The window did not {what}: {error}. It is as it was.")
    }
    match action {
        Action::Settings | Action::CheckForUpdates | Action::CustomFrontend => ask(app, "main", action),
        Action::PasteAsText => {
            let Some(page) = focused() else { return Ok(()) };
            // The page arms itself and asks for the paste; a page that does not answer still gets one, unarmed.
            unless_answered(app, PASTE_GRACE, |asked| &mut asked.paste, {
                let page = page.clone();
                move |app| drop(paste_text(&app.state::<Desktop>(), &page))
            });
            ask(app, page.label(), action)
        }
        Action::Reload | Action::ForceReload => {
            let ignore_cache = action == Action::ForceReload;
            unless_answered(app, RELOAD_GRACE, |asked| &mut asked.reload, move |app| drop(reload(app, ignore_cache)));
            ask(app, "main", action)
        }
        Action::ReloadHeld => {
            desktop.asked.lock().unwrap().reload = None;
            Ok(())
        }
        Action::ReloadNow | Action::ForceReloadNow => {
            desktop.asked.lock().unwrap().reload = None;
            reload(app, action == Action::ForceReloadNow)
        }
        Action::ToggleDevTools => devtools(app, false),
        Action::CloseDevTools => devtools(app, true),
        Action::CloseWindow => focused().map_or(Ok(()), |page| page.window().close().map_err(failed("close"))),
        Action::Quit => quit(app),
        Action::Undo => in_focused(Edit::Undo),
        Action::Redo => in_focused(Edit::Redo),
        Action::Cut => in_focused(Edit::Cut),
        Action::Copy => in_focused(Edit::Copy),
        Action::Paste => in_focused(Edit::Paste),
        Action::Delete => in_focused(Edit::Delete),
        Action::SelectAll => in_focused(Edit::SelectAll),
        Action::RestoreFrontend => {
            let (frontend, app) = (desktop.frontend.clone(), app.clone());
            let restoring = std::thread::Builder::new().name("ade-frontend-restore".into()).spawn(move || {
                if frontend.restore().is_err() {
                    let message = restore_failed(&app.state::<Desktop>());
                    notice(&app, message);
                }
            });
            restoring.map(drop).map_err(|error| format!("The bundled frontend was not restored: {error}. The custom frontend is still in use."))
        }
        Action::ZoomReset => zoom(app, |_| 0.0),
        Action::ZoomIn => zoom(app, |level| level + ZOOM_STEP),
        Action::ZoomOut => zoom(app, |level| level - ZOOM_STEP),
        Action::ToggleFullScreen => {
            let Some(window) = focused().map(|page| page.window()) else { return Ok(()) };
            let full = window.is_fullscreen().map_err(failed("change its full screen state"))?;
            window.set_fullscreen(!full).map_err(failed("change its full screen state"))
        }
        Action::Minimize => focused().map_or(Ok(()), |page| page.window().minimize().map_err(failed("minimize"))),
    }
}

/// What the page needs to know about the shell it runs in.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct DesktopState {
    /// Decides which keys and menus the page uses. The test harness may name another platform than the real one.
    platform: Platform,
    /// 0 is the actual size; one step is half a level, and the size is 1.2 to the power of the level.
    zoom: f64,
    /// Whether this build can open developer tools.
    devtools: bool,
    /// A development run: its frontend is the dev server's, not a bundled one.
    development: bool,
    /// Whether a middle click may paste the selection; false only where the desktop turns that off.
    primary_paste: bool,
    /// The rows of the application menu as built, for the tests and for a bug report.
    menu: Vec<String>,
    /// How often the page asked for the menu to pop up.
    menu_popups: u32,
    /// How often "Paste as Text" pasted into a page of the app.
    text_pastes: u32,
    /// How often it pasted into a browser tab's page instead, which had the keyboard.
    tab_text_pastes: u32,
}

/// Runs `run` off the async runtime's threads: it reads files, waits for a server or runs a program.
async fn blocking<T: Send + 'static>(app: AppHandle, run: impl FnOnce(&Desktop) -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || run(&app.state::<Desktop>())).await.map_err(|error| format!("Agent could not finish the request: {error}. Nothing was changed."))
}

/// The page calls this at each load. It also puts the saved zoom on the calling page: only now is it there.
#[tauri::command]
pub async fn desktop_state(app: AppHandle, webview: Webview) -> Result<DesktopState, String> {
    blocking(app, move |desktop| {
        let zoom = *desktop.zoom.lock().unwrap();
        let _ = webview.set_zoom(ZOOM_BASE.powf(zoom));
        DesktopState {
            platform: desktop.env.harness.platform.unwrap_or_else(Platform::current),
            zoom,
            devtools: DEVTOOLS,
            development: tauri::is_dev(),
            primary_paste: desktop.primary_paste.enabled(),
            menu: desktop.menu_rows.lock().unwrap().clone(),
            menu_popups: desktop.menu_popups.load(Ordering::Relaxed),
            text_pastes: desktop.text_pastes.load(Ordering::Relaxed),
            tab_text_pastes: desktop.tab_text_pastes.load(Ordering::Relaxed),
        }
    })
    .await
}

/// The main window resolves the device preference, including changes to the system language.
#[tauri::command]
pub fn desktop_menu_locale(app: AppHandle, locale: String) -> Result<(), String> {
    let locale = if menu::has_locale(&locale) { locale } else { "en".into() };
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let desktop = handle.state::<Desktop>();
        let mut current = desktop.menu_locale.lock().unwrap();
        if *current == locale {
            return;
        }
        *current = locale;
        drop(current);
        install_menu(&handle);
    })
    .map_err(|error| format!("Could not update the application menu: {error}"))
}

/// Does what the menu item for `action` does, for the calling page.
#[tauri::command]
pub fn desktop_menu_action(app: AppHandle, webview: Webview, action: Action) -> Result<(), String> {
    perform(&app, action, Some(&webview))
}

#[cfg(not(target_os = "macos"))]
fn popup(window: &Window, desktop: &Desktop, x: f64, y: f64) -> Result<(), String> {
    let menu = desktop.menu.lock().unwrap().clone().ok_or("The application menu was not built when Agent started, so it cannot open. Restart Agent; its log says why.")?;
    window.popup_menu_at(&menu, tauri::LogicalPosition::new(x, y)).map_err(|error| format!("The application menu did not open: {error}."))
}

#[cfg(target_os = "macos")]
fn popup(_: &Window, _: &Desktop, _: f64, _: f64) -> Result<(), String> {
    Err("On macOS the application menu is in the menu bar.".into())
}

/// Pops the application menu up at `x`, `y` of the calling window, as a lone Alt tap does off macOS.
#[tauri::command]
pub fn desktop_menu_popup(webview: Webview, desktop: State<Desktop>, x: f64, y: f64) -> Result<(), String> {
    desktop.menu_popups.fetch_add(1, Ordering::Relaxed);
    // A popped-up menu holds the app until someone dismisses it, which no test can; the harness counts the request.
    if desktop.env.harness.platform.is_some() {
        return Ok(());
    }
    popup(&webview.window(), &desktop, x, y)
}

/// The `agent://` links that arrived since the last call, oldest first.
#[tauri::command]
pub fn desktop_take_links(desktop: State<Desktop>) -> Vec<String> {
    desktop.links.take()
}

/// The next folder `agent app` asked for; `page` names this load of the page, so a reload gives up what it held.
#[tauri::command]
pub fn desktop_take_control(desktop: State<Desktop>, page: String) -> Option<ControlRequest> {
    desktop.broker.take(&page)
}

#[tauri::command]
pub fn desktop_control_reply(desktop: State<Desktop>, reply: ControlReply) {
    desktop.broker.complete(&reply);
}

/// The paste behind "Paste as Text": the page armed itself first, so the paste arrives as plain text.
#[tauri::command]
pub fn desktop_paste_text(webview: Webview, desktop: State<Desktop>) -> Result<(), String> {
    desktop.asked.lock().unwrap().paste = None;
    paste_text(&desktop, &webview)
}

#[tauri::command]
pub fn desktop_frontend_state(desktop: State<Desktop>) -> FrontendState {
    desktop.frontend.state()
}

/// Opens what the user typed once, without using it: the page shows what would be trusted.
#[tauri::command]
pub async fn desktop_frontend_check(app: AppHandle, input: String) -> Result<Candidate, String> {
    blocking(app, move |desktop| desktop.frontend.check(&input, &desktop.env.home)).await?
}

/// Saves and loads a frontend the user approved in the page's own dialog.
#[tauri::command]
pub async fn desktop_frontend_use(app: AppHandle, selection: Selection) -> Result<FrontendState, String> {
    blocking(app, move |desktop| {
        desktop.frontend.choose(&selection).map_err(|error| {
            if error != frontend::NOT_SAVED {
                return error;
            }
            format!("The choice could not be saved to {}, so nothing was changed. Check that the file is writable, then try again.", desktop.settings.path.display())
        })
    })
    .await?
}

#[tauri::command]
pub async fn desktop_frontend_restore(app: AppHandle) -> Result<FrontendState, String> {
    blocking(app, |desktop| desktop.frontend.restore().map_err(|_| restore_failed(desktop))).await?
}

#[tauri::command]
pub async fn desktop_frontend_retry(app: AppHandle) -> Result<FrontendState, String> {
    blocking(app, |desktop| desktop.frontend.retry()).await
}

#[derive(Clone, Copy)]
enum CliRequest {
    State,
    Install,
    Uninstall,
    AddToPath,
}

#[cfg(unix)]
fn cli(desktop: &Desktop, request: CliRequest) -> Result<CliCommandState, String> {
    // The CLI that ships with the app sits beside its executable.
    let bundled = desktop.env.harness.cli.clone().or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("agent")));
    let context = cli_command::Context {
        home: desktop.env.home.clone(),
        launcher: desktop.env.root.join("bin").join("agent"),
        bundled: bundled.unwrap_or_else(|| PathBuf::from("agent")),
        path: std::env::var_os("PATH").unwrap_or_default(),
        shell: std::env::var("SHELL").ok(),
        config_home: std::env::var("XDG_CONFIG_HOME").ok(),
        zdotdir: std::env::var("ZDOTDIR").ok(),
        macos: cfg!(target_os = "macos"),
    };
    match request {
        CliRequest::State => Ok(cli_command::state(&context)),
        CliRequest::Install => cli_command::install(&context),
        CliRequest::Uninstall => cli_command::uninstall(&context),
        CliRequest::AddToPath => cli_command::add_to_path(&context),
    }
}

#[cfg(not(unix))]
fn cli(_: &Desktop, request: CliRequest) -> Result<CliCommandState, String> {
    let state = cli_command::unsupported();
    match request {
        CliRequest::State => Ok(state),
        CliRequest::Install | CliRequest::Uninstall | CliRequest::AddToPath => Err(state.reason.unwrap_or_default()),
    }
}

#[tauri::command]
pub async fn desktop_cli_state(app: AppHandle) -> Result<CliCommandState, String> {
    blocking(app, |desktop| cli(desktop, CliRequest::State)).await?
}

#[tauri::command]
pub async fn desktop_cli_install(app: AppHandle) -> Result<CliCommandState, String> {
    blocking(app, |desktop| cli(desktop, CliRequest::Install)).await?
}

#[tauri::command]
pub async fn desktop_cli_uninstall(app: AppHandle) -> Result<CliCommandState, String> {
    blocking(app, |desktop| cli(desktop, CliRequest::Uninstall)).await?
}

#[tauri::command]
pub async fn desktop_cli_add_to_path(app: AppHandle) -> Result<CliCommandState, String> {
    blocking(app, |desktop| cli(desktop, CliRequest::AddToPath)).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_cdp_harness_reads_the_fake_variables() {
        let set = |name: &str| match name {
            "ADE_DESKTOP_FAKE_PLATFORM" => Some("linux".to_string()),
            "ADE_DESKTOP_FAKE_PRIMARY_PASTE" => Some("off".to_string()),
            "ADE_DESKTOP_FAKE_PASTE" => Some("count".to_string()),
            "ADE_DESKTOP_FAKE_CLI" => Some("/tmp/fixture/agent".to_string()),
            _ => None,
        };
        let args = |args: &[&str]| args.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(harness(args(&[]), set), Harness::default(), "a user's launch never reads them");
        assert_eq!(harness(args(&["--remote-debugging-port=nope", "/abs"]), set), Harness::default());
        let read = harness(args(&["--remote-debugging-port=9333"]), set);
        assert_eq!((read.platform, read.primary_paste, read.counted_paste), (Some(Platform::Linux), Some(false), true));
        #[cfg(unix)]
        assert_eq!(read.cli, Some(PathBuf::from("/tmp/fixture/agent")));
        // The harness without the variables, or with values that mean nothing, runs as the app does.
        let plain = || Harness { port: Some("--remote-debugging-port=9333".into()), ..Harness::default() };
        assert_eq!(harness(args(&["--remote-debugging-port=9333"]), |_| None), plain());
        assert_eq!(harness(args(&["--remote-debugging-port=9333"]), |name| Some(if name.ends_with("CLI") { String::new() } else { "maybe".to_string() })), plain());
    }

    #[test]
    fn a_users_launch_registers_links_and_a_test_or_a_developers_build_does_not() {
        assert_eq!(link_args(&Harness::default(), false), Some(Vec::new()));
        assert_eq!(link_args(&Harness::default(), true), None);
        let test = |on| Harness { port: Some("--remote-debugging-port=9333".into()), register_links: on, ..Harness::default() };
        assert_eq!(link_args(&test(false), false), None);
        assert_eq!(link_args(&test(true), true), Some(vec!["--remote-debugging-port=9333".to_string()]));
    }

    #[test]
    fn a_launch_opens_its_folders_as_projects_and_keeps_its_links_for_the_page() {
        let cwd = Path::new(if cfg!(windows) { r"C:\home\me" } else { "/home/me" });
        let args = ["--remote-debugging-port=9333", "agent://new?prompt=fix+it", "project"].map(String::from);
        assert_eq!(projects(&args, cwd), vec![Opened::Project { dir: cwd.join("project").to_string_lossy().into_owned() }]);
        assert_eq!(projects(&args[..2], cwd), Vec::new(), "a link is no folder");
    }

    #[test]
    fn what_is_saved_is_what_is_on_disk() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("desktop.json");
        let settings = Settings::open(path.clone());
        assert_eq!(*settings.saved.lock().unwrap(), Saved::default(), "no file is no choice");
        let selection = Selection::Directory { directory: "/work/dist".into() };
        settings.update(|saved| saved.zoom = 1.5).unwrap();
        settings.update(|saved| saved.frontend = Some(selection.clone())).unwrap();
        let reopened = Settings::open(path.clone());
        assert_eq!(*reopened.saved.lock().unwrap(), Saved { zoom: 1.5, frontend: Some(selection.clone()) });
        let on_disk: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(on_disk, serde_json::json!({ "zoom": 1.5, "frontend": { "kind": "directory", "directory": "/work/dist" } }));

        // A change that cannot be written is not kept in memory either, and the file stays as it was.
        let blocked = Settings { path: path.join("under-a-file.json"), saved: Mutex::new(Saved::default()) };
        assert!(blocked.update(|saved| saved.zoom = 2.0).is_err());
        assert_eq!(*blocked.saved.lock().unwrap(), Saved::default());

        // A file someone broke, or a size outside what Chromium shows, starts at the defaults without being rewritten.
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(*Settings::open(path.clone()).saved.lock().unwrap(), Saved::default());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        std::fs::write(&path, r#"{ "zoom": 40 }"#).unwrap();
        assert_eq!(Settings::open(path).saved.lock().unwrap().zoom, ZOOM_MAX);
    }

    #[test]
    fn the_zoom_limits_are_whole_steps_inside_what_chromium_shows() {
        assert!(ZOOM_BASE.powf(ZOOM_MIN) >= 0.25 && ZOOM_BASE.powf(ZOOM_MIN - ZOOM_STEP) < 0.25);
        assert!(ZOOM_BASE.powf(ZOOM_MAX) <= 5.0 && ZOOM_BASE.powf(ZOOM_MAX + ZOOM_STEP) > 5.0);
        assert_eq!((ZOOM_MIN / ZOOM_STEP).fract(), 0.0);
        assert_eq!((ZOOM_MAX / ZOOM_STEP).fract(), 0.0);
    }

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/desktop-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn desktop_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<DesktopState>()
                .register::<MenuRequest>()
                .register::<Notice>()
                .register::<ControlRequest>()
                .register::<ControlReply>()
                .register::<FrontendState>()
                .register::<Candidate>()
                .register::<CliCommandState>(),
        );
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/desktop.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // Layout and separators are not compared, so the file may pass through the web's formatter.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(plain(&std::fs::read_to_string(BINDINGS).unwrap()) == plain(&bindings), "ade/web/src/desktop-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it");
    }
}
