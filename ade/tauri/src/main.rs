#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod automations;
mod background;
mod bots;
mod branches;
mod browser;
mod cli_sessions;
mod client_access;
mod commands;
mod desktop;
mod devices;
mod diagnostics;
mod doctor;
mod environments;
mod external_mcp;
mod features;
mod file_preview;
mod files;
mod folder_dialog;
mod forge;
mod host_cli;
mod ipc;
mod keybindings;
mod linked_hosts;
#[cfg(target_os = "linux")]
mod linux_window;
mod local_page;
mod loopback_frames;
mod mcp_apps;
mod media;
mod mobile_terminal;
mod notice;
mod onboarding;
mod os;
mod outside;
mod pasted_keys;
#[cfg(test)]
mod permissions;
mod policy_cli;
mod project_settings;
mod project_sources;
mod projects;
mod providers;
mod review;
mod secret_provider;
mod settings;
mod sidebar;
mod speech;
mod term;
mod theme_cli;
mod themes;
mod thread;
mod tool_settings;
mod updates;
mod usage;
mod visual_mcp;
mod widgets;
mod window;
mod worktrees;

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
    /// `--bench-start`: the milliseconds to the first painted frame.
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
    /// The phone options are on (`features::phones`).
    phones: bool,
}

#[tauri::command]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
fn launch(launch: State<Launch>) -> Result<LaunchInfo, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let fake_agent = vec![exe.to_string_lossy().into_owned(), "--fake-agent".into()];
    Ok(LaunchInfo { bench: launch.bench, fake_agent, phones: features::phones() })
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
    #[cfg(target_os = "macos")]
    ade_core::terminal::prepare_pty();
    let args: Vec<String> = std::env::args().collect();
    #[cfg(windows)]
    if let Some(code) = environments::askpass_helper(&args) {
        std::process::exit(code);
    }
    // A bare word such as `theme` is a command, not a flag, a link or a file.
    #[cfg(windows)]
    if args.get(1).is_some_and(|word| word.bytes().all(|byte| byte.is_ascii_lowercase())) {
        ade_core::windows::attach_console();
    }
    #[cfg(target_os = "linux")]
    if matches!(args.as_slice(), [_, command, action, ..] if command == "browser" && action == "open") {
        std::process::exit(if term::open_browser(&args[3..]) { 0 } else { 1 });
    }
    let arg = |name: &str| args.iter().any(|arg| arg == name);
    if args.get(1).is_some_and(|argument| argument == ipc::pull_requests::FLAG) {
        return ipc::pull_requests::run();
    }
    if args.get(1).is_some_and(|argument| argument == "--device-mcp") {
        return devices::mcp::run();
    }
    if args.get(1).is_some_and(|argument| argument == linked_hosts::mcp::FLAG) {
        return linked_hosts::mcp::run();
    }
    if args.get(1).is_some_and(|argument| argument == speech::transcriber::FLAG) {
        return speech::transcriber::run();
    }
    #[cfg(not(target_os = "macos"))]
    if args.get(1).is_some_and(|argument| argument == speech::engine::FLAG) {
        return speech::engine::run();
    }
    if args.get(1).is_some_and(|argument| argument == visual_mcp::FLAG) {
        return visual_mcp::run();
    }
    if let Some(code) = linked_hosts::acp_bridge::cli(&args) {
        std::process::exit(code);
    }
    if let Some(code) =
        desktop::auth_cli(&args).or_else(|| desktop::link_cli(&args)).or_else(|| desktop::workflow_cli(&args)).or_else(|| linked_hosts::name::cli(&args)).or_else(|| host_cli::cli(&args))
    {
        std::process::exit(code);
    }
    if args.get(1).is_some_and(|argument| argument == bots::mcp::FLAG) {
        return bots::mcp::run();
    }
    if args.get(1).is_some_and(|argument| argument == browser::automation::mcp::FLAG) {
        return browser::automation::mcp::run();
    }
    if arg("--fake-agent") {
        return ade_core::fake::run();
    }
    if let Some(code) = policy_cli::run(&args).or_else(|| theme_cli::run(&args)).or_else(|| doctor::cli::run(&args)).or_else(|| diagnostics::cli::run(&args)) {
        std::process::exit(code);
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
    let bench_home = bench.map(|_| ade_core::fake::bench_home());
    if let Some(home) = &bench_home {
        // SAFETY: startup is still single-threaded. This also isolates agent serve's peer registry.
        unsafe { std::env::set_var("HOME", home.path()) };
    }
    // The end to end tests drive the window over CDP. A listening port lets any local process drive it, so only on ask.
    let debugging_port = args.iter().find_map(|arg| arg.strip_prefix("--remote-debugging-port=")).and_then(|port| port.parse().ok());
    let mut context = tauri::generate_context!();
    for window in &mut context.config_mut().app.windows {
        window.devtools = Some(desktop::DEVTOOLS);
        #[cfg(windows)]
        window::open_empty(window);
    }
    // The login item starts Agent for its work alone; the Dock or a second launch shows the window.
    if arg(background::stay::FLAG) {
        for window in &mut context.config_mut().app.windows {
            window.visible = false;
        }
    }
    let mut cef = tauri_runtime_cef::Cef::default();
    let debug_cache = debugging_port.map(|port| std::env::temp_dir().join(format!("ade-remote-debugging-{port}")));
    if let (Some(port), Some(cache)) = (debugging_port, &debug_cache) {
        // A profile that ever ran without the port keeps the server pinned off in its Local State, so a CDP run gets
        // its own cache root, away from the user's profile and its lock.
        cef = cef.remote_debugging(RemoteDebugging::Port { port, allowed_origins: Vec::new() }).root_cache_path(cache);
    }
    if let Some(home) = &bench_home {
        cef = cef.root_cache_path(home.path().join("cef"));
    }
    if bench.is_some() || debugging_port.is_some() {
        // A bench or test must not wait on a keychain prompt: macOS asks when another Chromium app owns "Chromium Safe Storage".
        cef = cef.secret_storage(tauri_runtime_cef::SecretStorage::Mock);
    }
    // Benches run on a store of their own, so they neither read the user's sessions nor write its layout. The end to
    // end tests give the app a home of their own.
    let root = match &bench_home {
        Some(home) => home.path().join(".agents/app"),
        None => std::env::home_dir().expect("a home directory").join(".agents").join("app"),
    };
    let instance = ade_core::instance::Launch { args: args[1..].to_vec(), cwd: std::env::current_dir().unwrap_or_default() };
    let socket = root.join("instance.sock");
    // Before CEF starts: a second CEF on the same profile stops, but hands the running one only its links.
    if bench.is_none() && ade_core::instance::hand_off(&socket, &instance) {
        return;
    }
    #[cfg(windows)]
    if let Err(error) = ade_core::windows::share_console() {
        eprintln!("ade: no console for the programs it starts: {error}");
    }
    // Finder, the Dock and `open` start an app in / with launchd's environment, which lacks the login shell's: the PATH
    // where agent CLIs, git and gh install, and the variables they read. Children inherit what is set here.
    if bench.is_none() && instance.cwd == Path::new("/") {
        for (key, value) in ade_core::agents::login_env(&std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into())).unwrap_or_default() {
            // Safe: no other thread reads the environment yet; the log's reader below is the second thread.
            unsafe { std::env::set_var(key, value) };
        }
    }
    // Chromium binds its singleton under TMPDIR, independently of our instance socket.
    // Keep the original cache and store paths above. Only an overlong temporary path
    // needs Linux's default, where Chromium creates its own private subdirectory.
    #[cfg(target_os = "linux")]
    if !linux_window::singleton_fits(&std::env::temp_dir()) {
        // SAFETY: still single-threaded, as for PATH above.
        unsafe { std::env::remove_var("TMPDIR") };
    }
    // A scratch folder is in no repository, even when the store sits inside one, such as a dotfiles checkout of ~/.agents.
    // Safe: as for PATH above. Children inherit it: the agent and the terminal see no repo either.
    unsafe { std::env::set_var("GIT_CEILING_DIRECTORIES", ade_core::workspace::git_ceiling(&root)) };
    #[cfg(target_os = "linux")]
    {
        linux_window::load_fonts();
        gtk4::glib::set_prgname(Some(desktop::WINDOW_CLASS));
    }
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
    // A replacement that failed before it could open the store must still be able to roll back.
    if bench.is_none() && updates::settle_launch(&root) {
        return;
    }
    #[cfg(target_os = "linux")]
    if !linux_window::sandbox::available() {
        linux_window::sandbox::explain();
        std::process::exit(1);
    }
    let store = match ade_core::store::Store::open(&root) {
        Ok(store) => store,
        Err(error) => {
            ade_core::log::last_words(&format!("ade: {error}"));
            if bench.is_none() && error.starts_with("Unrecognized or incomplete log ") {
                // Do not initialise a replacement store, agents, integrations or
                // the normal IPC surface when the index cannot be understood.
                let window = &mut context.config_mut().app.windows[0];
                window.url = tauri::WebviewUrl::App("startup-recovery.html".into());
                window.width = 560.0;
                window.height = 390.0;
                window.title = "Agent recovery".into();
                let result = tauri::Builder::default().runtime(cef).invoke_handler(tauri::generate_handler![window::quit]).run(context);
                if result.is_ok() {
                    return;
                }
            }
            std::process::exit(1);
        }
    };
    // On Linux and Windows Chromium opens the last profile used as it starts, even a removed one, and holds or fills it
    // while setup is deleting it. Sweep before starting CEF, after hand-off and store recovery.
    #[cfg(any(target_os = "linux", windows))]
    if bench.is_none() {
        // Match tauri-runtime-cef's default and pass the same root explicitly to both consumers.
        let cache = debug_cache.unwrap_or_else(|| dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(&context.config().identifier).join("cef"));
        browser::sweep_before_cef(&root, &cache);
        cef = cef.root_cache_path(cache);
    }
    let desktop = desktop::Desktop::new(desktop::Env::detect(&root), &instance.args, &instance.cwd);
    if !store.policy.allows("desktop") {
        ade_core::log::last_words(&format!("ade: {} does not allow the Agent desktop app on this computer.", store.policy.owner()));
        std::process::exit(1);
    }
    secret_provider::configure(&store);
    let clients = client_access::ClientAccess::open(&root);
    if let Err(error) = clients.apply_policy(&store.policy) {
        eprintln!("Cannot enforce managed client policy: {}", ade_core::log::redact(&error));
        std::process::exit(1);
    }
    let automations = automations::Automations::open(&root, &store.policy);
    let linked_hosts = linked_hosts::LinkedHosts::open(&root, &store.policy);
    let builder = tauri::Builder::default().runtime(cef);
    #[cfg(target_os = "linux")]
    let builder = builder.on_window_event(linux_window::on_window_event);
    #[cfg(not(windows))]
    let builder = builder.plugin(tauri_plugin_notification::init());
    let app = builder
        .enable_macos_default_menu(false)
        .on_menu_event(desktop::menu_event)
        .on_page_load(|webview, payload| {
            #[cfg(windows)]
            window::show_app(webview);
            loopback_frames::on_page_load(webview, payload);
        })
        .on_permission_request(|webview, kind| window::permission(webview.label(), kind))
        .manage(desktop)
        .manage(linked_hosts)
        .manage(background::Background::default())
        .manage(external_mcp::ExternalMcp::open(&root))
        .manage(sidebar::Missing(ade_core::sidebar::missing(&store)))
        .manage(std::sync::Mutex::new(store))
        .manage(Launch { started: Instant::now(), bench })
        .manage(os::Inbox::new(desktop::projects(&instance.args, &instance.cwd)))
        .manage(ipc::Sessions::default())
        .manage(term::Terminals::default())
        .manage(files::Watches::default())
        .manage(clients)
        .manage(onboarding::Onboarding::default())
        .manage(devices::Devices::default())
        .manage(automations)
        .manage(bots::Bots::open(&root))
        .manage(file_preview::Editors::default())
        .manage(environments::Environments::default())
        .manage(local_page::LocalPages::default())
        .manage(browser::Browsers::default())
        .manage(media::Media::new())
        .manage(speech::Speech::new())
        .manage(providers::Probes::default())
        .manage(worktrees::Worktrees::default())
        .invoke_handler(commands::all!(tauri::generate_handler))
        .setup(move |app| {
            let handle = app.handle().clone();
            #[cfg(target_os = "linux")]
            linux_window::start(&handle);
            #[cfg(windows)]
            {
                let (asked, ended) = (handle.clone(), handle.clone());
                let ask = move |folder: &std::path::Path| worktrees::vacating(&asked, folder).map(drop);
                let end = move |folder: &std::path::Path| worktrees::vacate(&ended, folder);
                let _ = ade_core::workspace::VACATE.set(ade_core::workspace::Vacate { ask: Box::new(ask), end: Box::new(end) });
            }
            app.manage(updates::init(&handle, &root, bench.is_none() && debugging_port.is_none()));
            app.manage(diagnostics::init(&handle, &root, bench.is_none()));
            notice::start(&handle)?;
            if bench.is_none() {
                pasted_keys::start(root.clone());
                browser::sweep_profiles(&handle);
                desktop::start(&handle);
                term::listen(&handle, &root);
                if let Err(error) = widgets::register(&handle) {
                    eprintln!("ade: {}", ade_core::log::redact(&error));
                }
                if let Err(error) = mobile_terminal::start(&handle) {
                    eprintln!("ade: {}", ade_core::log::redact(&error));
                }
                external_mcp::start(&handle);
                if let Err(error) = client_access::start(&handle) {
                    eprintln!("ade: {}", ade_core::log::redact(&error));
                }
                if let Err(error) = linked_hosts::start(&handle) {
                    eprintln!("ade: {}", ade_core::log::redact(&error));
                }
                forge::resume(&handle);
                if features::phones()
                    && let Err(error) = devices::listen_agents(&handle)
                {
                    eprintln!("ade: device tools unavailable: {}", ade_core::log::redact(&error.to_string()));
                }
                if let Err(error) = automations::start(&handle) {
                    eprintln!("ade: {}", ade_core::log::redact(&error));
                }
                if let Err(error) = bots::start(&handle) {
                    eprintln!("ade: {}", ade_core::log::redact(&error));
                }
                if let Err(error) = browser::automation::start(&handle) {
                    eprintln!("ade: browser tools unavailable: {}", ade_core::log::redact(&error));
                }
                background::start(&handle);
                keybindings::start(&handle);
                themes::start(&handle);
                ade_core::instance::listen(&socket, move |launch| desktop::deliver(&handle, &launch.args, &launch.cwd))?;
            }
            // The empty page can have loaded before Tauri knew its web view.
            #[cfg(windows)]
            if let Some(page) = app.get_webview("main") {
                window::show_app(&page);
            }
            Ok(())
        })
        .build(context);
    match app {
        // macOS hands links to the running app as an open URLs event, as does CEF for a second launch with a link.
        Ok(app) => app.run(|app, event| match event {
            tauri::RunEvent::Opened { urls } => desktop::deliver(app, &urls.iter().map(ToString::to_string).collect::<Vec<_>>(), Path::new("/")),
            // The user wants the work to go on without the window: a click on the Dock or a second launch brings it back.
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { api, .. }, .. } if label == "main" && app.get_webview("main").is_some() && background::stays(app) => {
                api.prevent_close();
                if let Some(window) = app.get_window("main") {
                    let _ = window.hide();
                }
            }
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => desktop::raise(app),
            // With a pop-out still open the native close button does not request application exit.
            // Give an active turn the same quit overlay while the main renderer can still handle it.
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { api, .. }, .. }
                if label == "main" && app.get_webview("main").is_some() && window::working(app.state()) =>
            {
                api.prevent_close();
                let _ = app.emit_to("main", "quit", ());
            }
            // A quit from the menu or the OS while a turn runs waits for the page's held key, as cmd-q in the page does.
            tauri::RunEvent::ExitRequested { code: None, api, .. } if app.get_webview("main").is_some() && window::working(app.state()) => {
                api.prevent_exit();
                // Hidden in the background it would ask where nobody looks.
                desktop::raise(app);
                let _ = app.emit_to("main", "quit", ());
            }
            tauri::RunEvent::ExitRequested { .. } => window::exiting(),
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } => {
                if label == "main" {
                    window::main_destroyed(app);
                }
                app.state::<ipc::Sessions>().forget_window(&label);
                devices::forget_window(app, &label);
                browser::forget_window(app, &label);
                app.state::<local_page::LocalPages>().close_window(&label);
            }
            tauri::RunEvent::Exit => {
                #[cfg(windows)]
                notice::clear();
                app.state::<browser::Browsers>().release_profiles();
                desktop::stop(app);
                linked_hosts::stop(app);
                external_mcp::stop(app);
                mobile_terminal::stop(app);
                client_access::stop(app);
                onboarding::stop_all(app);
                ade_core::store::settle();
                window::settle();
                #[cfg(unix)]
                ade_core::agents::rpc::terminate_all();
            }
            _ => {}
        }),
        // CEF fails to start when another ADE holds its profile; Chromium has already handed this launch to it.
        Err(error) => {
            eprintln!("Agent did not start: {error}. Another instance may be running.");
            std::process::exit(1);
        }
    }
}
