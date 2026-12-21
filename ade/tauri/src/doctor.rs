//! OPS-06 and the diagnostic part of CLI-09: Agent's store checked and repaired, T3 Code's `t3 doctor` and its
//! Settings → Database section the model (`plans/ade-t3-evidence/doctor.md`).
//!
//! `Agent doctor [--dry-run] [--fix]` (`cli`) runs before the app opens its store, so it also repairs a store Agent
//! will not start on. The window checks the store it runs on (`doctor_inspect`), runs the repairs a running store
//! allows (`doctor_repair`), and gives the command for the rest. `doctor_accounts` runs the Agent CLI's own
//! `agent doctor [--provider p]` on request.

pub mod accounts;
pub mod cli;
mod frames;
mod index;
mod inspect;
pub mod model;
mod repair;
mod report;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

use ade_core::store::Store;
use tauri::{AppHandle, Emitter as _, Manager as _, State};

use model::{AccountsReport, RepairId, RepairOutcome, Report};

/// The store the window runs on, the CLI's journals next to it, and the policy file.
fn paths(store: &Store) -> inspect::Paths {
    let root = store.root.clone();
    let cli_sessions = root.parent().map_or_else(|| root.join("sessions"), |agents| agents.join("sessions"));
    inspect::Paths { root, cli_sessions, policy: PathBuf::from(ade_core::policy::PATH) }
}

const UNAVAILABLE: &str = "The store is unavailable. Reopen Agent, then check again.";

/// The report on the store this window runs on. It only reads.
#[tauri::command]
pub async fn doctor_inspect(store: State<'_, Mutex<Store>>) -> Result<Report, String> {
    let paths = paths(&*store.lock().map_err(|_| UNAVAILABLE)?);
    tauri::async_runtime::spawn_blocking(move || report::report(&inspect::inspect(&paths), &cli::command()))
        .await
        .map_err(|error| format!("The check stopped early ({error}). Nothing was changed. Check again."))
}

/// Runs `repairs` the running store allows, then checks the store again. Repairs that need Agent closed are refused.
#[tauri::command]
pub async fn doctor_repair(app: AppHandle, repairs: Vec<RepairId>) -> Result<RepairOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Mutex<Store>>();
        let mut store = state.lock().map_err(|_| UNAVAILABLE)?;
        let paths = paths(&store);
        let inspection = inspect::inspect(&paths);
        let before: HashSet<String> = store.sessions().into_iter().map(|meta| meta.id).collect();
        let mut lines = Vec::new();
        let ran = repair::run(&inspection, &repairs, repair::Writer::Store(&mut store), &repair::free_space, &mut |said| {
            if let repair::Said::Line(line) = said {
                lines.push(line);
            }
        });
        let restored: Vec<String> = store.sessions().into_iter().map(|meta| meta.id).filter(|id| !before.contains(id)).collect();
        drop(store);
        // The sidebar reads the store again on this event.
        for id in restored {
            let _ = app.emit("session-progress", &id);
        }
        let report = report::report(&inspect::inspect(&paths), &cli::command());
        Ok(RepairOutcome { done: ran.done, lines, error: ran.error, report })
    })
    .await
    .map_err(|error| format!("The repair stopped early ({error}). Check the store again to see what changed."))?
}

/// The Agent CLI's `agent doctor [--provider p]`: one line per saved account, run only on request.
#[tauri::command]
pub async fn doctor_accounts(provider: Option<String>) -> Result<AccountsReport, String> {
    tauri::async_runtime::spawn_blocking(move || accounts::check("agent", provider.as_deref(), accounts::LIMIT))
        .await
        .map_err(|error| format!("The accounts check stopped early ({error}). Check again."))
}
