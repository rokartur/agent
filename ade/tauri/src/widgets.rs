//! Home Screen widgets (MOB-07, MOB-08): `~/.agents/widgets.json`, which an agent writes with the CLI's `WidgetSet`
//! (`cli/src/tools/widgets.rs`) and, with `AGENT_FEATURE_FLAGS=home_widgets`, an app outside Agent with
//! `agent_widget_set` (`mcp`, listed by `external_mcp`). Paired devices list, tap and delete them through client
//! access, and the device's page draws them. A private session has none: the CLI neither offers nor runs the tools in
//! one, and no caller is shown a widget of a session it may not see.

pub mod device;
pub mod mcp;
pub mod methods;
pub mod store;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tauri::AppHandle;

use crate::client_access;

/// How often the store's file is looked at for a change an agent made.
const POLL: Duration = Duration::from_secs(1);

/// Adds the widget methods to client access, and tells devices whenever the store changes. Called once at setup,
/// before client access starts.
pub fn register(app: &AppHandle) -> Result<(), String> {
    let home = std::env::home_dir().ok_or("Home Screen widgets are off: there is no home folder.")?;
    let path = store::path(&home);
    let flag = methods::flag_on(std::env::var("AGENT_FEATURE_FLAGS").ok().as_deref());
    client_access::extend(app, Arc::new(device::Widgets::new(app, path.clone(), flag)))?;
    let app = app.clone();
    let watching = std::thread::Builder::new().name("widgets".into()).spawn(move || watch(&app, &path));
    watching.map(drop).map_err(|error| format!("Home Screen widgets do not update on devices: {error}"))
}

/// A write replaces the file, so its time or size moves: devices hear of a change an agent made within `POLL`.
fn watch(app: &AppHandle, path: &Path) {
    let stamp = || std::fs::metadata(path).ok().map(|meta| (meta.modified().ok(), meta.len()));
    let mut seen = stamp();
    loop {
        std::thread::sleep(POLL);
        let now = stamp();
        if now != seen {
            seen = now;
            client_access::emit(app, methods::EVENT, json!({}));
        }
    }
}
