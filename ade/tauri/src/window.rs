//! The window's panes and pop-out windows: the layout record in the index, the sessions tabs show, and a tab in a window
//! of its own.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ade_core::layout::{Layout, Tab};
use ade_core::store::Store;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

/// What a tab shows of a session: its title in the tab, its folder and branch in the pane's subtitle.
#[derive(Debug, Serialize, specta::Type)]
pub struct SessionInfo {
    pub id: String,
    pub title: String,
    pub archived: bool,
    pub project: String,
    pub cwd: String,
    /// `cwd` with the home folder as `~`.
    pub folder: String,
    pub branch: Option<String>,
    /// The agent's command line; empty for the default agent.
    pub command: Vec<String>,
}

/// The saved layout made fit to show, or the default one.
#[tauri::command]
pub fn layout(store: State<Mutex<Store>>) -> Layout {
    let store = store.lock().unwrap();
    let saved = store.layout().and_then(|record| Layout::read(&record)).unwrap_or_default();
    // shortcut: terminal tabs are not restored until the terminal ticket keeps terminals across a restart (#506).
    saved.restored(|session| store.session(session).is_some_and(|meta| !meta.archived), |_| false)
}

#[tauri::command]
pub fn save_layout(store: State<Mutex<Store>>, layout: Layout) -> Result<(), String> {
    store.lock().unwrap().save_layout(layout.record())
}

/// `~/.agents/app/keybindings.json` as the gpui ADE writes it: a command id to its key, or to null for no key. A broken
/// file is reported and leaves every default in place.
#[tauri::command]
pub fn keybindings(store: State<Mutex<Store>>) -> BTreeMap<String, Option<String>> {
    let path = store.lock().unwrap().root.join("keybindings.json");
    ade_core::store::read_json(&path)
        .unwrap_or_else(|error| {
            eprintln!("ade: {error}");
            None
        })
        .unwrap_or_default()
}

/// Sets command `id`'s key in `keybindings.json`: `key`, or none when null; `default` drops the line, back to the
/// default key. A broken file stays as it is and the error says why.
#[tauri::command]
pub fn set_keybinding(store: State<Mutex<Store>>, id: String, key: Option<String>, default: bool) -> Result<BTreeMap<String, Option<String>>, String> {
    let store = store.lock().unwrap();
    let path = store.root.join("keybindings.json");
    let mut overrides: BTreeMap<String, Option<String>> = ade_core::store::read_json(&path)?.unwrap_or_default();
    if default {
        overrides.remove(&id);
    } else {
        overrides.insert(id, key);
    }
    ade_core::store::write_json(&path, &serde_json::to_value(&overrides).expect("a map of strings serializes"))?;
    Ok(overrides)
}

/// The stored sessions, the most recently updated first.
#[tauri::command]
pub async fn sessions(app: AppHandle) -> Vec<SessionInfo> {
    let metas = app.state::<Mutex<Store>>().lock().unwrap().sessions();
    // One `git` per folder: many sessions share one.
    let mut branches: HashMap<String, Option<String>> = HashMap::new();
    let home = std::env::home_dir().map(|home| home.to_string_lossy().into_owned()).unwrap_or_default();
    let mut sessions = Vec::new();
    for meta in metas {
        let branch = branches.entry(meta.cwd.clone()).or_insert_with(|| ade_core::workspace::branch(Path::new(&meta.cwd))).clone();
        let folder = match meta.cwd.strip_prefix(&home) {
            Some(rest) if !home.is_empty() => format!("~{rest}"),
            _ => meta.cwd.clone(),
        };
        sessions.push(SessionInfo {
            id: meta.id.clone(),
            title: meta.title.clone(),
            archived: meta.archived,
            project: meta.project().to_string(),
            cwd: meta.cwd,
            folder,
            branch,
            command: meta.command.clone(),
        });
    }
    sessions
}

/// Whether a turn runs: quitting then waits for a held key.
#[tauri::command]
pub fn working(store: State<Mutex<Store>>) -> bool {
    !store.lock().unwrap().running().is_empty()
}

/// Set once the app exits: its pop-out windows close then, and give no tab back to a main window going away too.
static EXITING: AtomicBool = AtomicBool::new(false);

pub fn exiting() {
    EXITING.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    exiting();
    app.exit(0);
}

/// Shows `tab` in a window of its own; when that window closes, the main window gets the tab back as a `popped_in`
/// event.
#[tauri::command]
pub fn pop_out(app: AppHandle, tab: Tab, title: String) -> Result<(), String> {
    static POPPED: AtomicUsize = AtomicUsize::new(0);
    let label = format!("pop-{}", POPPED.fetch_add(1, Ordering::Relaxed));
    let query = serde_json::to_string(&tab).map_err(|error| error.to_string())?;
    let url = format!("index.html#/pop-out?tab={}", encode(&query));
    let window = WebviewWindowBuilder::new(&app, &label, WebviewUrl::App(url.into())).title(title).inner_size(720., 560.).build().map_err(|error| error.to_string())?;
    let main = app.clone();
    window.on_window_event(move |event| {
        // Emitting to the main window while CEF shuts down crashed the quit on Windows (0xC0000005) and Linux in CI.
        if let tauri::WindowEvent::Destroyed = event
            && !EXITING.load(Ordering::Relaxed)
        {
            let _ = main.emit_to("main", "popped_in", &tab);
            main.state::<crate::files::Watches>().forget(&label, None);
        }
    });
    Ok(())
}

/// Percent-encodes everything but letters and digits, for a query value.
fn encode(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}
