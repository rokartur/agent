#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::time::Instant;

use tauri::{AppHandle, State};

struct Launch {
    started: Instant,
    /// `--bench-start`: print the milliseconds to the first painted frame and quit, as the gpui app does.
    bench_start: bool,
}

#[tauri::command]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The page calls this on its first frame on screen.
#[tauri::command]
fn first_paint(app: AppHandle, launch: State<Launch>, user_agent: String) {
    if !launch.bench_start {
        return;
    }
    let first_paint_ms = launch.started.elapsed().as_millis();
    println!("{}", serde_json::json!({ "first_paint_ms": first_paint_ms, "user_agent": user_agent }));
    app.exit(0);
}

#[tauri_runtime_cef::cef_entry_point]
fn main() {
    let launch = Launch { started: Instant::now(), bench_start: std::env::args().any(|arg| arg == "--bench-start") };
    let mut cef = tauri_runtime_cef::Cef::default();
    if launch.bench_start {
        // A bench must not wait on a keychain prompt: macOS asks when another Chromium app owns "Chromium Safe Storage".
        cef = cef.secret_storage(tauri_runtime_cef::SecretStorage::Mock);
    }
    let app = tauri::Builder::default().runtime(cef).manage(launch).invoke_handler(tauri::generate_handler![version, first_paint]).build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|_, _| {}),
        // CEF fails to start when another ADE holds its profile; Chromium has already handed this launch to it.
        Err(error) => {
            eprintln!("ADE did not start: {error}. Another ADE may be running.");
            std::process::exit(1);
        }
    }
}
