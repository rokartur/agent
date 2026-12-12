#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ipc;

use std::time::Instant;

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};

struct Launch {
    started: Instant,
    bench: Option<Bench>,
}

/// A bench the page runs, then reports with `first_paint` or `finish_bench`, and the app quits.
#[derive(Clone, Copy, Debug, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Bench {
    /// `--bench-start`: the milliseconds to the first painted frame, as the gpui app prints them.
    Start,
    /// `--bench-streams`: 8 fake agent sessions streaming through the IPC contract at once.
    Streams,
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

/// Prints the page's bench report as one JSON line and quits.
#[tauri::command]
fn finish_bench(app: AppHandle, report: Value) {
    println!("{report}");
    app.exit(0);
}

#[tauri_runtime_cef::cef_entry_point]
fn main() {
    let arg = |name: &str| std::env::args().any(|arg| arg == name);
    if arg("--fake-agent") {
        return ade_core::fake::run();
    }
    let bench = if arg("--bench-start") {
        Some(Bench::Start)
    } else if arg("--bench-streams") {
        Some(Bench::Streams)
    } else {
        None
    };
    let mut cef = tauri_runtime_cef::Cef::default();
    if bench.is_some() {
        // A bench must not wait on a keychain prompt: macOS asks when another Chromium app owns "Chromium Safe Storage".
        cef = cef.secret_storage(tauri_runtime_cef::SecretStorage::Mock);
    }
    let app = tauri::Builder::default()
        .runtime(cef)
        .manage(Launch { started: Instant::now(), bench })
        .manage(ipc::Sessions::default())
        .invoke_handler(tauri::generate_handler![version, launch, first_paint, finish_bench, ipc::subscribe, ipc::start_session, ipc::send_prompt, ipc::cancel_turn, ipc::answer, ipc::close_session])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|_, _| {}),
        // CEF fails to start when another ADE holds its profile; Chromium has already handed this launch to it.
        Err(error) => {
            eprintln!("ADE did not start: {error}. Another ADE may be running.");
            std::process::exit(1);
        }
    }
}
