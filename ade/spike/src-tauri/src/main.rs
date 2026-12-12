#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod term;

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tauri::ipc::Channel;
use tauri::webview::WebviewBuilder;
use tauri::{AppHandle, LogicalPosition, LogicalSize, WebviewUrl, WebviewWindowBuilder, WindowBuilder};

// The gpui bench's numbers: 8 sessions, 2,000 chunks each at 200 a second, a paragraph every 20 chunks.
const SESSIONS: u8 = 8;
const CHUNKS: usize = 2000;
const PER_SECOND: u128 = 200;

fn epoch_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
}

/// One line per mark on stdout, read by `bench.ts`.
#[tauri::command]
fn mark(name: String) {
    println!("{{\"mark\":\"{name}\",\"at\":{}}}", epoch_ms());
}

#[tauri::command]
fn report(json: String) {
    println!("{{\"report\":{json}}}");
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// Streams every session's chunks, coalesced to one message per 16 ms as the IPC contract plans.
#[tauri::command]
fn stream(channel: Channel<Vec<(u8, String)>>) {
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut sent = 0;
        while sent < CHUNKS {
            std::thread::sleep(Duration::from_millis(16));
            let due = ((start.elapsed().as_millis() * PER_SECOND / 1000) as usize).min(CHUNKS);
            let mut batch = Vec::new();
            for n in sent..due {
                for session in 0..SESSIONS {
                    batch.push((session, if n % 20 == 19 { format!("chunk{n}.\n\n") } else { format!("chunk{n} ") }));
                }
            }
            sent = due;
            if !batch.is_empty() && channel.send(batch).is_err() {
                return;
            }
        }
    });
}

#[tauri_runtime_cef::cef_entry_point]
fn main() {
    tauri::Builder::default()
        .runtime(tauri_runtime_cef::Cef::default())
        .manage(term::Terminals::default())
        .invoke_handler(tauri::generate_handler![mark, report, quit, stream, term::term_open, term::term_write, term::term_close])
        .setup(|app| {
            let (width, height) = (1200., 800.);
            // SPIKE_PAGE=term.html?impl=xterm: the terminal candidates of #495 instead of the stream page.
            let page = WebviewUrl::App(std::env::var("SPIKE_PAGE").unwrap_or_else(|_| "index.html".into()).into());
            // SPIKE_BROWSER=<url>: the browser tab's shape, a second web view beside the app page.
            match std::env::var("SPIKE_BROWSER") {
                Ok(url) => {
                    let window = WindowBuilder::new(app, "main").title("ADE spike").inner_size(width, height).build()?;
                    window.add_child(WebviewBuilder::new("main", page), LogicalPosition::new(0., 0.), LogicalSize::new(width / 2., height))?;
                    window.add_child(WebviewBuilder::new("browser", WebviewUrl::External(url.parse()?)), LogicalPosition::new(width / 2., 0.), LogicalSize::new(width / 2., height))?;
                }
                Err(_) => {
                    WebviewWindowBuilder::new(app, "main", page).title("ADE spike").inner_size(width, height).build()?;
                }
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the spike runs");
}
