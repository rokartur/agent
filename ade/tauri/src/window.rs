//! The window's panes and pop-out windows: the layout record in the index, the sessions tabs show, and a tab in a window
//! of its own.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ade_core::layout::{Layout, Tab};
use ade_core::store::Store;
use serde::Serialize;
use tauri::webview::{PermissionKind, PermissionResponse};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl};

/// Has the main window open an empty page, for `show_app` to replace. A first page that takes over a second is loaded
/// again by the runtime every 100 ms, five seconds long, and each attempt ends the one before it, so a slow start took
/// longer still. The runtime leaves an empty page alone.
#[cfg(windows)]
pub fn open_empty(window: &mut tauri::utils::config::WindowConfig) {
    window.url = WebviewUrl::External("about:blank".parse().unwrap());
}

/// Shows the app in the main window if it is still empty.
#[cfg(windows)]
pub fn show_app(page: &tauri::Webview) {
    if page.label() != "main" {
        return;
    }
    let app = page.config().build.dev_url.as_ref().filter(|_| tauri::is_dev()).map_or("http://tauri.localhost/", tauri::Url::as_str);
    // Replaced, so that Back does not lead to the empty page.
    if let Err(error) = page.eval(format!("if (location.href === 'about:blank') location.replace({app:?})")) {
        eprintln!("ade: the window did not open its page: {error}");
    }
}

/// What a tab shows of a session: its title in the tab, its folder and branch in the pane's subtitle.
#[derive(Debug, Serialize, specta::Type)]
pub struct SessionInfo {
    pub id: String,
    pub title: String,
    pub project: String,
    pub cwd: String,
    /// The absolute path on the session host. Never treat it as a local path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_cwd: Option<String>,
    /// The host that owns remote_cwd, as named by agent serve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer: Option<ade_core::event::ThreadTransfer>,
    /// A side chat is accessible through its parent and its own panel, never as the default session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side_parent: Option<String>,
    /// Keep a private thread out of the webview's per-device navigation storage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private: Option<bool>,
    /// `cwd` with the home folder as `~`.
    pub folder: String,
    pub branch: Option<String>,
    /// Pull requests already linked to this thread. Reading the palette never calls a forge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_requests: Option<Vec<String>>,
    /// An untouched new thread can use the welcome view without a duplicate row.
    pub pristine: bool,
    /// The agent's command line; empty for the default agent.
    pub command: Vec<String>,
}

/// The saved layout made fit to show, or the default one.
#[tauri::command]
pub fn layout(store: State<Mutex<Store>>) -> Layout {
    let store = store.lock().unwrap();
    let saved = store.layout().and_then(|record| Layout::read(&record)).unwrap_or_default();
    let live = |session: &str| store.session(session).is_some_and(|meta| !meta.archived);
    saved.restored(live, |terminal| terminal.rsplit_once('-').is_some_and(|(owner, _)| live(owner)) && crate::term::kept_output(&store.root, terminal))
}

#[tauri::command]
pub fn save_layout(store: State<Mutex<Store>>, layout: Layout) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let persistent = layout.for_storage(|id| store.session(id).is_some_and(|session| !session.private));
    store.save_layout(persistent.record())
}

/// Agent 0.1.138 and older store a command id to its key, or to null for no key. A newer entry
/// must not invalidate the other commands or be converted to an unassigned key.
#[tauri::command]
pub fn keybindings(store: State<Mutex<Store>>) -> BTreeMap<String, Option<String>> {
    let path = store.lock().unwrap().root.join("keybindings.json");
    shortcut_document(&path).map(|values| known_shortcuts(&values)).unwrap_or_else(|error| {
        eprintln!("ade: {error}");
        BTreeMap::new()
    })
}

/// Sets command `id`'s key in `keybindings.json`: `key`, or none when null; `default` drops the line, back to the
/// default key. A broken file stays as it is and the error says why.
#[tauri::command]
pub fn set_keybinding(store: State<Mutex<Store>>, id: String, key: Option<String>, default: bool) -> Result<BTreeMap<String, Option<String>>, String> {
    let path = store.lock().unwrap().root.join("keybindings.json");
    update_shortcut(&path, id, key, default)
}

fn shortcut_document(path: &Path) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let Some(document) = ade_core::store::read_json(path)? else { return Ok(serde_json::Map::new()) };
    match document {
        serde_json::Value::Object(map) if !map.contains_key("version") && !map.contains_key("schema_version") => Ok(map),
        _ => Err(format!("Unrecognized shortcut format in {}. The file is unchanged. Open it with a compatible Agent or restore a backup.", path.display())),
    }
}

fn known_shortcuts(values: &serde_json::Map<String, serde_json::Value>) -> BTreeMap<String, Option<String>> {
    values.iter().filter(|(_, key)| key.is_string() || key.is_null()).map(|(id, key)| (id.clone(), key.as_str().map(String::from))).collect()
}

fn update_shortcut(path: &Path, id: String, key: Option<String>, default: bool) -> Result<BTreeMap<String, Option<String>>, String> {
    let _guard = ade_core::store::edit_guard(path)?;
    let mut overrides = shortcut_document(path)?;
    if overrides.get(&id).is_some_and(|entry| !entry.is_string() && !entry.is_null()) {
        return Err("This shortcut uses an unsupported format. Open it with a compatible Agent to edit it.".into());
    }
    if default {
        overrides.remove(&id);
    } else {
        overrides.insert(id, serde_json::Value::from(key));
    }
    let known = known_shortcuts(&overrides);
    ade_core::store::write_json(path, &serde_json::Value::Object(overrides))?;
    Ok(known)
}

/// The sessions not archived, the most recently updated first.
#[tauri::command]
pub async fn sessions(app: AppHandle) -> Vec<SessionInfo> {
    let metas = app.state::<Mutex<Store>>().lock().unwrap().sessions();
    // One `git` per folder: many sessions share one.
    let mut branches: HashMap<String, Option<String>> = HashMap::new();
    let home = std::env::home_dir().map(|home| home.to_string_lossy().into_owned()).unwrap_or_default();
    let mut sessions = Vec::new();
    for meta in metas.into_iter().filter(|meta| !meta.archived) {
        let remote_cwd = meta.remote_cwd().map(str::to_owned);
        let remote_host = meta.remote_host().map(str::to_owned);
        let (branch, folder) = if let Some(host) = &remote_host {
            (None, remote_cwd.as_ref().map(|remote| format!("{host}:{remote}")).unwrap_or_else(|| host.clone()))
        } else {
            let branch = branches.entry(meta.cwd.clone()).or_insert_with(|| ade_core::workspace::branch(Path::new(&meta.cwd))).clone();
            let folder = match meta.cwd.strip_prefix(&home) {
                Some(rest) if !home.is_empty() => format!("~{rest}"),
                _ => meta.cwd.clone(),
            };
            (branch, folder)
        };
        let pristine = meta.title.is_empty() && meta.draft.is_empty() && meta.draft_attachments.is_empty() && meta.stash.is_empty() && !meta.working && !meta.failed && !meta.unread;
        let pull_requests: Vec<_> = meta.links.iter().filter(|(kind, _)| kind == "pr").map(|(_, number)| number.to_string()).collect();
        sessions.push(SessionInfo {
            pull_requests: (!pull_requests.is_empty()).then_some(pull_requests),
            side_parent: (meta.side && !meta.forked_from.is_empty()).then(|| meta.forked_from.clone()),
            private: meta.private.then_some(true),
            transfer: crate::ipc::transfer::stored(&meta),
            pristine,
            id: meta.id.clone(),
            title: meta.title.clone(),
            project: meta.project().to_string(),
            cwd: meta.cwd,
            remote_cwd,
            remote_host,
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

/// Answers a page that asks for a permission. The app's own windows read the clipboard: Chromium's question about it never
/// shows on Linux, so a paste from the terminal's menu waited forever. A browser tab's page keeps Chromium's own answer.
pub fn permission(label: &str, kind: PermissionKind) -> PermissionResponse {
    if kind == PermissionKind::ClipboardRead && (label == "main" || label.starts_with("pop-")) { PermissionResponse::Allow } else { PermissionResponse::Default }
}

/// Set once the app exits: its pop-out windows close then, and give no tab back to a main window going away too.
static EXITING: AtomicBool = AtomicBool::new(false);

pub fn exiting() {
    EXITING.store(true, Ordering::Relaxed);
}

/// The main window owns all detached tabs. Once it is gone there is no renderer
/// to accept a returned tab, even if a pop-out is still keeping CEF alive.
pub fn main_destroyed(app: &AppHandle) {
    if !EXITING.swap(true, Ordering::Relaxed) && app.windows().keys().any(|label| label.starts_with("pop-")) {
        app.exit(0);
    }
}

/// Runs what the closed windows left for Chromium's next tick. It reports a browser closed before it deletes it, and CEF's
/// shutdown crashes over one that is still there: a quit on Linux and Windows then ended in a segmentation fault now and then.
pub fn settle() {
    #[cfg(not(target_os = "macos"))]
    for _ in 0..10 {
        tauri_runtime_cef::cef::do_message_loop_work();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    exiting();
    app.exit(0);
}

/// Shows `tab` in a window of its own; when that window closes, the main window gets the tab back as a `popped_in`
/// event.
#[tauri::command]
pub fn pop_out(app: AppHandle, tab: Tab, title: String, session: Option<String>) -> Result<String, String> {
    static POPPED: AtomicUsize = AtomicUsize::new(0);
    let label = format!("pop-{}", POPPED.fetch_add(1, Ordering::Relaxed));
    let query = serde_json::to_string(&tab).map_err(|error| error.to_string())?;
    // Keep the selected session in this window only. JSON quoting preserves even numeric ids in the router.
    let owner = serde_json::to_string(&session).map_err(|error| error.to_string())?;
    let url = format!("index.html#/pop-out?tab={}&session={}", encode(&query), encode(&owner));
    #[cfg(target_os = "linux")]
    let window = crate::linux_window::pop_out(&app, &label, title, WebviewUrl::App(url.into()))?;
    #[cfg(not(target_os = "linux"))]
    let window = tauri::WebviewWindowBuilder::new(&app, &label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(720., 560.)
        .devtools(crate::desktop::DEVTOOLS)
        .build()
        .map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "macos"))]
    crate::app_icon::restore(&app);
    let main = app.clone();
    let opened = label.clone();
    window.on_window_event(move |event| {
        // Emitting to the main window while CEF shuts down crashed the quit on Windows (0xC0000005) and Linux in CI.
        if let tauri::WindowEvent::Destroyed = event
            && !EXITING.load(Ordering::Relaxed)
        {
            let _ = main.emit_to("main", "popped_in", &tab);
            main.state::<crate::files::Watches>().forget(&label, None);
        }
    });
    Ok(opened)
}

/// Reveal an existing pop-out without interrupting the conversation or moving its tab.
#[tauri::command]
pub fn reveal_pop_out(window: tauri::Window, label: String) -> Result<(), String> {
    if window.label() != "main" || !label.starts_with("pop-") {
        return Err("Only the main window can reveal a detached tab.".into());
    }
    let popup = window.get_window(&label).ok_or("The separate window is no longer open.")?;
    popup.unminimize().and_then(|()| popup.show()).and_then(|()| popup.set_focus()).map_err(|error| error.to_string())
}

/// Only the main window can request a return. The child saves its drafts before
/// destroying itself, following the same path as an explicit return in the child.
#[tauri::command]
pub fn request_pop_in(window: tauri::Window, label: String, session: String) -> Result<(), String> {
    if window.label() != "main" || !label.starts_with("pop-") {
        return Err("Only the main window can request a detached tab.".into());
    }
    let popup = window.get_window(&label).ok_or("The separate window is no longer open.")?;
    popup.emit_to(label, "return_pop_out", serde_json::json!({ "session": session })).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn return_pop_out(window: tauri::Window, focus: bool) -> Result<(), String> {
    if !window.label().starts_with("pop-") {
        return Err("Only a separate window can return a tab.".into());
    }
    let main = window.get_window("main").ok_or("The main window is no longer open.")?;
    window.destroy().map_err(|error| error.to_string())?;
    if focus && !EXITING.load(Ordering::Relaxed) {
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
    Ok(())
}

/// Percent-encodes everything but letters and digits, for a query value.
fn encode(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

#[cfg(test)]
mod shortcut_tests {
    use super::{known_shortcuts, shortcut_document, update_shortcut};
    use serde_json::json;

    #[test]
    fn a_new_shortcut_shape_does_not_hide_existing_keys_or_disappear_on_reset() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("keybindings.json");
        let extra = json!({"sequence":["secondary-a", "secondary-b"], "scope":{"file":true}});
        let data = json!({"ade::New":extra, "ade::Disabled":null, "ade::Old":"secondary-u"});
        std::fs::write(&file, data.to_string()).unwrap();
        let known = known_shortcuts(&shortcut_document(&file).unwrap());
        assert_eq!(known.len(), 2);
        assert_eq!(known["ade::Old"].as_deref(), Some("secondary-u"));
        assert_eq!(known["ade::Disabled"], None);
        assert!(update_shortcut(&file, "ade::New".into(), None, true).is_err());
        update_shortcut(&file, "ade::Old".into(), Some("secondary-y".into()), false).unwrap();
        update_shortcut(&file, "ade::Old".into(), None, true).unwrap();
        let saved = shortcut_document(&file).unwrap();
        assert!(!saved.contains_key("ade::Old"));
        assert_eq!(saved["ade::New"], extra);
        assert!(saved["ade::Disabled"].is_null());
    }

    #[test]
    fn malformed_or_newer_shortcut_documents_are_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("keybindings.json");
        for bytes in ["{", "null", "[]", r#"{"version":3,"commands":{}}"#] {
            std::fs::write(&file, bytes).unwrap();
            assert!(update_shortcut(&file, "ade::ToggleSidebar".into(), Some("secondary-b".into()), false).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), bytes);
        }
    }
}
