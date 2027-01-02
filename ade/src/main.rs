//! Agent's desktop app: a Tauri window in the system's web view over `ade-host`.

// No console beside the window; a debug build keeps it for what it prints.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_icon;
mod badge;
mod chooser;
mod commands;
mod copy_file;
mod drops;
#[cfg(target_os = "macos")]
mod keyboard;
mod menu;
#[cfg(not(windows))]
mod notices;
mod pages;
#[cfg(test)]
mod permissions;
mod shell;
mod storage;
mod theme;
mod tray;
mod turns;
#[cfg_attr(not(target_os = "macos"), path = "voices_other.rs")]
mod voices;
mod window;

use std::path::Path;
use std::process::exit;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ade_host::shell::AppHandle as Host;
use ade_host::{Refused, desktop};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::ipc::Invoke;
use tauri::{RunEvent, State};

/// A bench the page runs, then reports with `first_paint` or `finish_bench`, and the app quits. `web/bench/run.ts` reads
/// the marks and the report from stdout.
#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Bench {
    /// `--bench-start`: the milliseconds to the first painted frame.
    Start,
    /// `--bench-streams`: 8 fake agents stream at once, then nothing happens.
    Streams,
    /// `--bench-terminal`: a terminal printing 10 MB/s, the time from a key to its painted echo, then 16 full terminals.
    Terminal,
}

struct Launch {
    started: Instant,
    bench: Option<Bench>,
}

#[derive(Serialize)]
struct LaunchInfo {
    bench: Option<Bench>,
    /// This app as a fake ACP agent, for the benches.
    fake_agent: [String; 2],
    phones: bool,
}

#[tauri::command]
fn version() -> &'static str {
    ade_host::version()
}

/// The page asks this first: from here on it answers a question whether to quit, and has taken over what was kept for it.
#[tauri::command]
fn launch(launch: State<Launch>) -> Result<LaunchInfo, String> {
    window::answers();
    if launch.bench.is_none() {
        storage::taken(&ade_host::root());
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    Ok(LaunchInfo { bench: launch.bench, fake_agent: [exe.to_string_lossy().into_owned(), "--fake-agent".into()], phones: ade_host::features::phones() })
}

/// The page calls this on its first frame on screen.
#[tauri::command]
fn first_paint(host: Host, launch: State<Launch>, user_agent: String) {
    if launch.bench == Some(Bench::Start) {
        println!("{}", json!({ "first_paint_ms": launch.started.elapsed().as_millis(), "user_agent": user_agent }));
        host.exit(0);
    }
}

/// A bench's phase begins: the runner samples the processes' CPU time and memory there.
#[tauri::command]
fn mark(name: String) {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    println!("{}", json!({ "mark": name, "at": at }));
}

#[tauri::command]
fn finish_bench(host: Host, report: Value) {
    println!("{}", json!({ "report": report }));
    host.exit(0);
}

/// The system's accent as `#rrggbb`: CSS AccentColor is not it in every web view. Not async on macOS, which resolves it
/// on the main thread.
#[cfg(not(target_os = "linux"))]
#[tauri::command]
fn system_accent() -> Option<String> {
    ade_host::shell::task::block_on(ade_host::system_accent())
}

#[cfg(target_os = "linux")]
#[tauri::command]
async fn system_accent() -> Option<String> {
    ade_host::system_accent().await
}

macro_rules! handler {
    ($([$($($command:ident)::+),* $(,)?]),*) => {
        |invoke: Invoke| match invoke.message.command() {
            $($(commands::name!($($command)::+))|* => {
                fn bracket(invoke: Invoke) -> bool {
                    let handler: fn(Invoke) -> bool = tauri::generate_handler![$($($command)::+),*];
                    handler(invoke)
                }
                bracket(invoke)
            })*
            _ => false,
        }
    };
}

fn main() {
    let started = Instant::now();
    #[cfg(target_os = "macos")]
    ade_core::terminal::prepare_pty();
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = ade_host::command(&args) {
        exit(code);
    }
    let asked = |name: &str| args.iter().any(|arg| arg == name);
    let bench = [("--bench-start", Bench::Start), ("--bench-streams", Bench::Streams), ("--bench-terminal", Bench::Terminal)].into_iter().find(|(name, _)| asked(name)).map(|(_, bench)| bench);
    let bench_home = bench.map(|_| ade_core::fake::bench_home());
    if let Some(home) = &bench_home {
        // SAFETY: no other thread runs yet. This also keeps `agent serve`'s peer registry apart.
        unsafe { std::env::set_var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }, home.path()) };
    }
    let root = ade_host::root();
    let store = match ade_host::prepare(&root, &args, bench.is_some()) {
        Ok(store) => Some(store),
        Err(Refused::Elsewhere) => return,
        Err(Refused::Failed(_)) => exit(1),
        Err(Refused::Unreadable(error)) => {
            eprintln!("ade: {error}");
            None
        }
    };
    let (host, requests) = ade_host::shell::app();
    // A link that launches the app arrives before the host is ready for it, and waits here until then.
    let early = Arc::new(Mutex::new(Vec::new()));
    let (waiting, shared) = (early.clone(), host.clone());
    // The login item starts Agent for its work alone; the Dock or a second launch shows the window.
    let hidden = asked(ade_host::background::stay::FLAG);
    let app = tauri::Builder::default()
        .runtime(tauri_runtime_wry::Wry::default())
        .enable_macos_default_menu(false)
        .manage(host.clone())
        .manage(Launch { started, bench })
        .manage(menu::Keys::default())
        .on_menu_event(menu::chosen)
        .on_page_load(window::loaded)
        .on_permission_request(|webview, kind| window::permission(webview.label(), kind))
        .on_web_content_process_terminate(|webview, _| {
            eprintln!("ade: the web view of {} ended and starts again", webview.label());
            let _ = webview.reload();
        })
        .invoke_handler(commands::all!(handler))
        .setup(move |app| {
            let app = app.handle();
            shell::serve(app, requests);
            let Some(store) = store else {
                window::recovery(app)?;
                return Ok(());
            };
            ade_host::start(&host, &root, store, &args, ade_host::Launch { bench: bench.is_some(), served: false })?;
            menu::set(app);
            app_icon::restore(app, &host);
            #[cfg(target_os = "macos")]
            keyboard::watch();
            #[cfg(not(windows))]
            notices::start(app);
            window::main(app, &root, bench.is_some(), hidden)?;
            tray::start(app);
            #[cfg(target_os = "macos")]
            window::answer_termination(app);
            let early = std::mem::take(&mut *early.lock().unwrap());
            if !early.is_empty() {
                desktop::deliver(&host, &early, Path::new("/"));
            }
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = app.unwrap_or_else(|error| {
        eprintln!("ade: Agent did not start: {error}");
        // Most often WebView2 is missing, and a release has no console to say so.
        #[cfg(windows)]
        // SAFETY: both texts end with a zero and live through the call.
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
            MessageBoxW(None, &windows::core::HSTRING::from(format!("Agent did not start: {error}")), windows::core::w!("Agent"), MB_ICONERROR);
        }
        exit(1)
    });
    app.run(move |app, event| match event {
        RunEvent::Opened { urls } => {
            let urls: Vec<String> = urls.iter().map(ToString::to_string).collect();
            if shared.try_state::<desktop::Desktop>().is_some() {
                desktop::deliver(&shared, &urls, Path::new("/"));
            } else {
                waiting.lock().unwrap().extend(urls);
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => desktop::raise(&shared),
        RunEvent::WindowEvent { label, event, .. } => window::heard(app, &label, &event),
        RunEvent::ExitRequested { .. } => ade_host::window::exiting(),
        RunEvent::Exit => {
            pages::settle();
            // Over a store it cannot read the host never started.
            if shared.try_state::<ade_host::Launch>().is_some() {
                ade_host::stop(&shared);
            }
        }
        _ => {}
    });
    drop(bench_home);
}
