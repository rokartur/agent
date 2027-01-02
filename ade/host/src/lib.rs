//! What Agent's desktop app does behind its window: sessions, agents, terminals, the browser, linked computers, the
//! clients other apps use, updates. Nothing here draws. The window's side calls these functions, hears what changed
//! (`shell::Event`) and does what only a window can (`shell::Request`).

pub mod app_icon;
pub mod automations;
pub mod background;
pub mod bots;
pub mod branches;
pub mod browser;
pub mod cli_sessions;
pub mod client_access;
pub mod desktop;
pub mod devices;
pub mod diagnostics;
pub mod doctor;
pub mod environments;
pub mod external_mcp;
pub mod features;
pub mod file_preview;
pub mod files;
pub mod folder_dialog;
pub mod forge;
pub mod host_cli;
mod invoke;
pub mod ipc;
pub mod keybindings;
#[cfg(target_os = "macos")]
#[path = "../../../cli/src/large_blocks.rs"]
mod large_blocks;
pub mod linked_hosts;
pub mod local_page;
pub mod mcp_apps;
pub mod media;
pub mod message_secrets;
pub mod mobile_terminal;
pub mod notice;
pub mod onboarding;
pub mod open_vsx;
pub mod os;
pub mod outside;
pub mod pasted_keys;
pub mod policy_cli;
pub mod project_settings;
pub mod project_sources;
pub mod projects;
pub mod providers;
pub mod review;
pub mod secret_provider;
mod serve;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod speech;
pub mod term;
pub mod theme_cli;
pub mod themes;
pub mod thread;
pub mod tool_settings;
pub mod updates;
pub mod usage;
pub mod view;
pub mod visual_mcp;
pub mod widgets;
pub mod window;
pub mod worktrees;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ade_core::store::Store;

use crate::shell::AppHandle;

#[cfg(target_os = "macos")]
#[global_allocator]
static ALLOCATOR: large_blocks::LargeBlocks = large_blocks::LargeBlocks;

/// The flag of a launch by the end to end tests: no updates, no log file, and the fakes their environment names. Any
/// other launch, the user's included, does what it does whatever its environment holds.
pub const HARNESS: &str = "--harness";

pub fn harness() -> bool {
    std::env::args().any(|arg| arg == HARNESS)
}

/// How this process was started.
#[derive(Default)]
pub struct Launch {
    /// Runs on a store of its own that ends with it: no agents, updates or services of the user's.
    pub bench: bool,
    /// Runs without a window for a paired browser (`serve`).
    pub served: bool,
}

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The OS accent as `#rrggbb`. Main thread: macOS resolves it there for the app's appearance.
#[cfg(not(target_os = "linux"))]
pub async fn system_accent() -> Option<String> {
    ade_core::accent::system().map(|rgb| format!("#{rgb:06x}"))
}

#[cfg(target_os = "linux")]
pub async fn system_accent() -> Option<String> {
    ade_core::accent::portal().await.map(|rgb| format!("#{rgb:06x}"))
}

/// Runs the helper or command this launch asks for instead of the window, and answers with its exit code; None for a
/// launch that opens the window.
pub fn command(args: &[String]) -> Option<i32> {
    #[cfg(windows)]
    if let Some(code) = environments::askpass_helper(args) {
        return Some(code);
    }
    // A bare word such as `theme` is a command, not a flag, a link or a file.
    #[cfg(windows)]
    if args.get(1).is_some_and(|word| word.bytes().all(|byte| byte.is_ascii_lowercase())) {
        ade_core::windows::attach_console();
    }
    if let Some(code) = term::page_command(args) {
        return Some(code);
    }
    let helper: Option<fn()> = match args.get(1).map(String::as_str) {
        Some(ipc::pull_requests::FLAG) => Some(ipc::pull_requests::run),
        Some("--device-mcp") => Some(devices::mcp::run),
        Some(linked_hosts::mcp::FLAG) => Some(linked_hosts::mcp::run),
        Some(speech::transcriber::FLAG) => Some(speech::transcriber::run),
        #[cfg(not(target_os = "macos"))]
        Some(speech::engine::FLAG) => Some(speech::engine::run),
        Some(visual_mcp::FLAG) => Some(visual_mcp::run),
        Some(bots::mcp::FLAG) => Some(bots::mcp::run),
        Some(browser::automation::mcp::FLAG) => Some(browser::automation::mcp::run),
        _ if args.iter().any(|arg| arg == "--fake-agent") => Some(ade_core::fake::run),
        _ => None,
    };
    if let Some(run) = helper {
        run();
        return Some(0);
    }
    linked_hosts::acp_bridge::cli(args)
        .or_else(|| desktop::auth_cli(args))
        .or_else(|| desktop::workflow_cli(args))
        .or_else(|| host_cli::cli(args))
        .or_else(|| policy_cli::run(args))
        .or_else(|| theme_cli::run(args))
        .or_else(|| doctor::cli::run(args))
        .or_else(|| diagnostics::cli::run(args))
        .or_else(|| serve::run(args))
}

/// Where Agent keeps its store; a bench has a home of its own.
pub fn root() -> PathBuf {
    std::env::home_dir().expect("a home directory").join(".agents").join("app")
}

/// Why no window opens.
pub enum Refused {
    /// Another Agent runs and has this launch now, or the version before an update starts in this one's place.
    Elsewhere,
    /// The store's index is of a newer Agent or damaged: only the recovery window may open. What is wrong with it.
    Unreadable(String),
    Failed(String),
}

/// Readies the process and opens the store. It changes the environment, so it runs before anything starts a thread.
pub fn prepare(root: &Path, args: &[String], bench: bool) -> Result<Store, Refused> {
    if !bench {
        take_over(root, args)?;
    }
    let store = open(root, bench)?;
    if !store.policy.allows("desktop") {
        let refused = format!("{} does not allow the Agent desktop app on this computer.", store.policy.owner());
        ade_core::log::last_words(&format!("ade: {refused}"));
        return Err(Refused::Failed(refused));
    }
    Ok(store)
}

/// Hands this launch to the Agent that runs on the store, or makes this process the one that does.
fn take_over(root: &Path, args: &[String]) -> Result<(), Refused> {
    let launch = ade_core::instance::Launch { args: args.get(1..).unwrap_or_default().to_vec(), cwd: std::env::current_dir().unwrap_or_default() };
    let _ = std::fs::create_dir_all(root);
    let asked = Instant::now();
    loop {
        if ade_core::instance::hand_off(&root.join("instance.sock"), &launch) {
            if let Some(port) = ade_core::instance::noted_port(root)
                && !args.iter().any(|arg| arg == background::stay::FLAG)
            {
                let url = format!("http://127.0.0.1:{port}");
                eprintln!("ade: Agent runs without a window here and is served at {url}. Stop `serve` to open its window.");
                let _ = open::that_detached(url);
            }
            return Err(Refused::Elsewhere);
        }
        if ade_core::instance::claim(root) {
            return Ok(());
        }
        // Another Agent holds the store and does not listen yet, or no longer.
        if asked.elapsed() > Duration::from_secs(10) {
            let refused = "Another Agent is starting or ending on this computer. Try again in a moment.";
            eprintln!("ade: {refused}");
            return Err(Refused::Failed(refused.into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Opens the store of the one Agent on it.
fn open(root: &Path, bench: bool) -> Result<Store, Refused> {
    #[cfg(windows)]
    if let Err(error) = ade_core::windows::share_console() {
        eprintln!("ade: no console for the programs it starts: {error}");
    }
    // Finder, the Dock and `open` start an app in / with launchd's environment, which lacks the login shell's: the PATH
    // where agent CLIs, git and gh install, and the variables they read. Children inherit what is set here.
    if !bench && std::env::current_dir().is_ok_and(|cwd| cwd == Path::new("/")) {
        for (key, value) in ade_core::agents::login_env(&std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into())).unwrap_or_default() {
            // SAFETY: no other thread reads the environment yet; the log's reader below is the second thread.
            unsafe { std::env::set_var(key, value) };
        }
    }
    // A scratch folder is in no repository, even when the store sits inside one, such as a dotfiles checkout of ~/.agents.
    // SAFETY: as for PATH above. Children inherit it: the agent and the terminal see no repo either.
    unsafe { std::env::set_var("GIT_CEILING_DIRECTORIES", ade_core::workspace::git_ceiling(root)) };
    #[cfg(target_os = "macos")]
    os::skip_window_restoration();
    if let Err(error) = std::fs::create_dir_all(root) {
        eprintln!("ade: {}: {error}", root.display());
    }
    if !bench
        && !harness()
        && let Err(error) = ade_core::log::capture(&ade_core::log::log_path(root))
    {
        eprintln!("ade: no log file: {error}");
    }
    // A replacement that failed before it could open the store must still be able to roll back.
    if !bench && updates::settle_launch(root) {
        return Err(Refused::Elsewhere);
    }
    Store::open(root).map_err(|error| {
        ade_core::log::last_words(&format!("ade: {error}"));
        // Do not initialise a replacement store, agents or integrations when the index cannot be understood.
        if error.starts_with("Unrecognized or incomplete log ") { Refused::Unreadable(error) } else { Refused::Failed(error) }
    })
}

/// Puts the host's state behind `app` and, but for a bench, starts its services. The window opens after it.
pub fn start(app: &AppHandle, root: &Path, store: Store, args: &[String], launch: Launch) -> Result<(), String> {
    let Launch { bench, served } = launch;
    let cwd = std::env::current_dir().unwrap_or_default();
    let args = args.get(1..).unwrap_or_default();
    ade_core::agents::built_in::install(root);
    secret_provider::configure(&store);
    let clients = client_access::ClientAccess::open(root);
    clients.apply_policy(&store.policy).map_err(|error| format!("Cannot enforce managed client policy: {}", ade_core::log::redact(&error)))?;
    app.manage(desktop::Desktop::new(desktop::Env::detect(root), args, &cwd));
    app.manage(linked_hosts::LinkedHosts::open(root, &store.policy));
    app.manage(background::Background::default());
    app.manage(external_mcp::ExternalMcp::open(root));
    app.manage(automations::Automations::open(root, &store.policy));
    app.manage(sidebar::Missing(ade_core::sidebar::missing(&store)));
    app.manage(std::sync::Mutex::new(store));
    app.manage(launch);
    app.manage(os::Inbox::new(desktop::projects(args, &cwd)));
    app.manage(ipc::Sessions::default());
    app.manage(term::Terminals::default());
    app.manage(files::Watches::default());
    app.manage(files::Listings::default());
    app.manage(clients);
    app.manage(onboarding::Onboarding::default());
    app.manage(devices::Devices::default());
    app.manage(bots::Bots::open(root));
    app.manage(file_preview::Editors::default());
    app.manage(environments::Environments::default());
    app.manage(local_page::LocalPages::default());
    app.manage(browser::Browsers::default());
    app.manage(media::Media::default());
    app.manage(speech::Speech::default());
    app.manage(providers::Probes::default());
    app.manage(worktrees::Worktrees::default());
    #[cfg(windows)]
    {
        let (asked, ended) = (app.clone(), app.clone());
        let ask = move |folder: &Path| worktrees::vacating(&asked, folder).map(drop);
        let end = move |folder: &Path| worktrees::vacate(&ended, folder);
        let _ = ade_core::workspace::VACATE.set(ade_core::workspace::Vacate { ask: Box::new(ask), end: Box::new(end) });
    }
    app.manage(updates::init(app, root, !bench && !served && !harness()));
    app.manage(diagnostics::init(app, root, !bench));
    notice::start(app).map_err(|error| error.to_string())?;
    if bench {
        return Ok(());
    }
    let tell = |what: &str, started: Result<(), String>| {
        if let Err(error) = started {
            eprintln!("ade: {what}{}", ade_core::log::redact(&error));
        }
    };
    pasted_keys::start(root.to_path_buf());
    browser::sweep_profiles(app);
    desktop::start(app);
    term::listen(app, root);
    tell("", widgets::register(app));
    tell("", mobile_terminal::start(app));
    external_mcp::start(app);
    tell("", client_access::start(app));
    tell("", linked_hosts::start(app));
    forge::resume(app);
    providers::recovery::restore(app);
    if features::phones() {
        tell("device tools unavailable: ", devices::listen_agents(app).map_err(|error| error.to_string()));
    }
    tell("", automations::start(app));
    tell("", bots::start(app));
    tell("browser tools unavailable: ", browser::automation::start(app));
    background::start(app);
    if served {
        providers::maintenance::repeat(app);
    }
    keybindings::start(app);
    themes::start(app);
    let handle = app.clone();
    let deliver = move |launch: ade_core::instance::Launch| {
        if !served {
            desktop::deliver(&handle, &launch.args, &launch.cwd);
        }
    };
    ade_core::instance::listen(&root.join("instance.sock"), deliver).map_err(|error| error.to_string())
}

/// What closing a window or quitting comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Go ahead.
    Now,
    /// Only hide: the work goes on without the window.
    Hide,
    /// A turn runs: the window asks first.
    Ask,
}

/// The user closes the main window.
pub fn closing(app: &AppHandle) -> Leave {
    if background::stays(app) {
        Leave::Hide
    } else if window::working(app.state()) {
        Leave::Ask
    } else {
        Leave::Now
    }
}

/// The user quits from the menu, the keyboard or the system.
pub fn quitting(app: &AppHandle) -> Leave {
    if !window::working(app.state()) {
        return Leave::Now;
    }
    // Hidden in the background it would ask where nobody looks.
    desktop::raise(app);
    Leave::Ask
}

/// Window `label` is gone, and with it what it had open.
pub fn window_closed(app: &AppHandle, label: &str) {
    app.closed(label);
    app.state::<ipc::Sessions>().forget_window(label);
    app.state::<files::Watches>().forget(label, None);
    devices::forget_window(app, label);
    browser::forget_window(app, label);
    app.state::<speech::Speech>().forget_window(label);
    app.state::<local_page::LocalPages>().close_window(label);
}

/// Ends what runs, as the process ends.
pub fn stop(app: &AppHandle) {
    #[cfg(windows)]
    notice::clear();
    desktop::stop(app);
    linked_hosts::stop(app);
    external_mcp::stop(app);
    mobile_terminal::stop(app);
    client_access::stop(app);
    onboarding::stop_all(app);
    ade_core::store::settle();
    ade_core::workspace::ahead::stop();
    #[cfg(unix)]
    ade_core::agents::rpc::terminate_all();
}
