#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod files;
mod folder_dialog;
mod forge;
mod ipc;
mod local_page;
mod os;
mod projects;
mod review;
mod settings;
mod sidebar;
mod speech;
mod term;
mod thread;
mod window;

use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_runtime_cef::RemoteDebugging;

struct Launch {
    started: Instant,
    bench: Option<Bench>,
}

/// A bench the page runs, then reports with `first_paint` or `finish_bench`, and the app quits. `ade/web/bench/run.ts`
/// reads the marks and the report from stdout.
#[derive(Clone, Copy, Debug, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Bench {
    /// `--bench-start`: the milliseconds to the first painted frame, as the gpui app prints them.
    Start,
    /// `--bench-streams`: 8 fake agent sessions stream at once, then idle.
    Streams,
    /// `--bench-terminal`: a terminal printing 10 MB/s, the key to painted echo time, then 16 full terminals.
    Terminal,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct LaunchInfo {
    bench: Option<Bench>,
    /// This app as a fake ACP agent, for the benches and tests.
    fake_agent: Vec<String>,
}

#[tauri::command]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
fn launch(launch: State<Launch>) -> Result<LaunchInfo, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    Ok(LaunchInfo { bench: launch.bench, fake_agent: vec![exe.to_string_lossy().into_owned(), "--fake-agent".into()] })
}

/// The page calls this on its first frame on screen.
#[tauri::command]
fn first_paint(app: AppHandle, launch: State<Launch>, user_agent: String) {
    if !matches!(launch.bench, Some(Bench::Start)) {
        return;
    }
    let first_paint_ms = launch.started.elapsed().as_millis();
    println!("{}", serde_json::json!({ "first_paint_ms": first_paint_ms, "user_agent": user_agent }));
    app.exit(0);
}

/// A bench phase boundary, where the bench runner samples the process tree's CPU time and RSS.
#[tauri::command]
fn mark(name: String) {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    println!("{}", serde_json::json!({ "mark": name, "at": at }));
}

/// The OS accent as `#rrggbb`. Chromium's CSS AccentColor is its own blue, not the OS's. A sync command runs on the
/// main thread, where macOS resolves the accent for the app's appearance.
#[cfg(not(target_os = "linux"))]
#[tauri::command]
fn system_accent() -> Option<String> {
    ade_core::accent::system().map(|rgb| format!("#{rgb:06x}"))
}

#[cfg(target_os = "linux")]
#[tauri::command]
async fn system_accent() -> Option<String> {
    ade_core::accent::portal().await.map(|rgb| format!("#{rgb:06x}"))
}

/// Prints the page's bench report as one JSON line and quits.
#[tauri::command]
fn finish_bench(app: AppHandle, report: Value) {
    println!("{}", serde_json::json!({ "report": report }));
    app.exit(0);
}

#[tauri_runtime_cef::cef_entry_point]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().any(|arg| arg == name);
    if arg("--fake-agent") {
        return ade_core::fake::run();
    }
    let bench = if arg("--bench-start") {
        Some(Bench::Start)
    } else if arg("--bench-streams") {
        Some(Bench::Streams)
    } else if arg("--bench-terminal") {
        Some(Bench::Terminal)
    } else {
        None
    };
    // The end to end tests drive the window over CDP. A listening port lets any local process drive it, so only on ask.
    let debugging_port = args.iter().find_map(|arg| arg.strip_prefix("--remote-debugging-port=")).and_then(|port| port.parse().ok());
    let mut cef = tauri_runtime_cef::Cef::default();
    if let Some(port) = debugging_port {
        // A profile that ever ran without the port keeps the server pinned off in its Local State, so a CDP run gets
        // its own cache root, away from the user's profile and its lock.
        cef = cef.remote_debugging(RemoteDebugging::Port { port, allowed_origins: Vec::new() }).root_cache_path(std::env::temp_dir().join(format!("ade-remote-debugging-{port}")));
    }
    if bench.is_some() || debugging_port.is_some() {
        // A bench or test must not wait on a keychain prompt: macOS asks when another Chromium app owns "Chromium Safe Storage".
        cef = cef.secret_storage(tauri_runtime_cef::SecretStorage::Mock);
    }
    // Benches run on a store of their own, so they neither read the user's sessions nor write its layout. The end to
    // end tests give the app a home of their own.
    let root = match bench {
        Some(_) => std::env::temp_dir().join(format!("ade-bench-{}", std::process::id())),
        None => std::env::home_dir().expect("a home directory").join(".agents").join("app"),
    };
    let instance = ade_core::instance::Launch { args: args[1..].to_vec(), cwd: std::env::current_dir().unwrap_or_default() };
    let socket = root.join("instance.sock");
    // Before CEF starts: a second CEF on the same profile stops, but hands the running one only its links.
    if bench.is_none() && ade_core::instance::hand_off(&socket, &instance) {
        return;
    }
    // Finder, the Dock and `open` start an app in / with launchd's environment, which lacks the login shell's: the PATH
    // where agent CLIs, git and gh install, and the variables they read. Children inherit what is set here.
    if bench.is_none() && instance.cwd == Path::new("/") {
        for (key, value) in ade_core::agents::login_env(&std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into())).unwrap_or_default() {
            // Safe: no other thread reads the environment yet; the log's reader below is the second thread.
            unsafe { std::env::set_var(key, value) };
        }
    }
    // A scratch folder is in no repository, even when the store sits inside one, such as a dotfiles checkout of ~/.agents.
    // Safe: as for PATH above. Children inherit it: the agent and the terminal see no repo either.
    unsafe { std::env::set_var("GIT_CEILING_DIRECTORIES", ade_core::workspace::git_ceiling(&root)) };
    #[cfg(target_os = "macos")]
    os::skip_window_restoration();
    if let Err(error) = std::fs::create_dir_all(&root) {
        eprintln!("ade: {}: {error}", root.display());
    }
    if bench.is_none()
        && debugging_port.is_none()
        && let Err(error) = ade_core::log::capture(&ade_core::log::log_path(&root))
    {
        eprintln!("ade: no log file: {error}");
    }
    let store = match ade_core::store::Store::open(&root) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("ade: {error}");
            std::process::exit(1);
        }
    };
    let app = tauri::Builder::default()
        .manage(local_page::LocalPages::default())
        .manage(browser::BrowserDesign::default())
        .register_asynchronous_uri_scheme_protocol("adefile", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let tab = ctx.webview_label().to_owned();
            tauri::async_runtime::spawn_blocking(move || responder.respond(app.state::<local_page::LocalPages>().serve(&tab, &request)));
        })
        .runtime(cef)
        .manage(sidebar::Missing(ade_core::sidebar::missing(&store)))
        .manage(std::sync::Mutex::new(store))
        .plugin(tauri_plugin_notification::init())
        .manage(Launch { started: Instant::now(), bench })
        .manage(os::Inbox::new(os::from_args(&instance.args, &instance.cwd)))
        .manage(ipc::Sessions::default())
        .manage(speech::Speech::new())
        .manage(term::Terminals::default())
        .manage(files::Watches::default())
        .invoke_handler(tauri::generate_handler![
            version,
            launch,
            first_paint,
            mark,
            finish_bench,
            system_accent,
            ipc::subscribe,
            ipc::start_session,
            ipc::send_prompt,
            ipc::cancel_turn,
            ipc::answer,
            ipc::close_session,
            ipc::show_thread,
            ipc::warm_session,
            ipc::folder_missing,
            ipc::choose_session_folder,
            ipc::set_option,
            ipc::setup_to_ask,
            ipc::start_in_worktree,
            ipc::save_attachment,
            os::snapshot_windows,
            os::snapshot_window,
            speech::dictation_available,
            speech::dictation_start,
            speech::dictation_stop,
            ipc::agents_on_path,
            ipc::switch_agent,
            thread::open_terminal_link,
            review::session_changes,
            files::session_listing,
            files::read_image_file,
            files::read_text_file,
            files::file_blame,
            files::watch_files,
            files::unwatch_files,
            files::write_text_file,
            files::search_files,
            files::search_sessions,
            review::review_prompt,
            review::review_images,
            term::term_open,
            term::term_write,
            term::term_close,
            term::term_resize,
            os::take_opened,
            os::notify,
            os::set_badge,
            window::layout,
            window::save_layout,
            window::keybindings,
            settings::settings_view,
            settings::set_setting,
            settings::set_setting_text,
            settings::add_mcp_server,
            settings::remove_mcp_server,
            settings::start_triage,
            browser::browser_servers,
            browser::browser_recent,
            browser::browser_open,
            browser::browser_place,
            browser::browser_action,
            forge::forge_list,
            forge::forge_item,
            forge::forge_act,
            forge::forge_guide,
            forge::link_session,
            projects::projects,
            projects::project_form,
            projects::add_project,
            projects::save_project_field,
            window::set_keybinding,
            window::sessions,
            window::pop_out,
            window::working,
            window::quit,
            sidebar::sidebar,
            sidebar::file_sessions,
            sidebar::restore_sessions,
            sidebar::set_unread,
            sidebar::activity,
            sidebar::drop_session,
            sidebar::set_project,
            sidebar::session_card,
            thread::session_records,
            thread::mark_seen,
            thread::rename_session,
            thread::copy_thread,
            thread::rewind_session,
            thread::save_draft,
            thread::session_files,
            thread::attachment_preview,
            thread::open_link
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            os::on_notification_click(&handle)?;
            if bench.is_none() {
                ade_core::instance::listen(&socket, move |launch| os::deliver(&handle, os::from_args(&launch.args, &launch.cwd)))?;
            }
            Ok(())
        })
        .build(tauri::generate_context!());
    match app {
        // macOS hands links to the running app as an open URLs event, as does CEF for a second launch with a link.
        Ok(app) => app.run(|app, event| match event {
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } => app.state::<local_page::LocalPages>().close_window(&label),
            // macOS hands links to the running app as an open URLs event, as does CEF for a second launch with a link.
            tauri::RunEvent::Opened { urls } => os::deliver(app, os::from_args(&urls.iter().map(ToString::to_string).collect::<Vec<_>>(), Path::new("/"))),
            // A quit from the menu or the OS while a turn runs waits for the page's held key, as cmd-q in the page does.
            tauri::RunEvent::ExitRequested { code: None, api, .. } if !app.state::<std::sync::Mutex<ade_core::store::Store>>().lock().unwrap().running().is_empty() => {
                api.prevent_exit();
                let _ = app.emit_to("main", "quit", ());
            }
            tauri::RunEvent::ExitRequested { .. } => window::exiting(),
            _ => {}
        }),
        // CEF fails to start when another ADE holds its profile; Chromium has already handed this launch to it.
        Err(error) => {
            eprintln!("ADE did not start: {error}. Another ADE may be running.");
            std::process::exit(1);
        }
    }
}
