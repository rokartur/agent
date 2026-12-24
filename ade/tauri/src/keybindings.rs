//! `keybindings.json` for the window's shortcut editors, as T3 Code's server keeps its file: the text as it is on disk,
//! a write that replaces only the text the editor read, a way to open it in an editor, and a watch that tells the
//! windows whenever it changes, so an edit made by hand works on the next key press. The gpui ADE reads the same file
//! (`ade/src/keys.rs`); `window::keybindings` and `window::set_keybinding` stay for frontends from before these.

mod file;

use std::path::PathBuf;
use std::sync::Mutex;

use ade_core::store::Store;
use tauri::{AppHandle, Emitter, Manager, State};

pub use file::KeyFile;

fn path(store: &Mutex<Store>) -> PathBuf {
    store.lock().unwrap().root.join("keybindings.json")
}

/// keybindings.json now: its text, none when there is no file, or why it cannot be read.
#[tauri::command]
pub fn keybinding_file(store: State<Mutex<Store>>) -> KeyFile {
    file::read(&path(&store))
}

/// Replaces keybindings.json with `text` if it still holds `expected`, the text the editor read (none: there was no
/// file). Text that is no keybindings document, or a file that changed meanwhile, leaves the file as it is.
#[tauri::command]
pub fn write_keybinding_file(store: State<Mutex<Store>>, expected: Option<String>, text: String) -> Result<KeyFile, String> {
    file::write(&path(&store), expected.as_deref(), &text)
}

/// Opens keybindings.json in the system's editor for it, writing an empty object first where there is no file.
#[tauri::command]
pub fn open_keybinding_file(store: State<Mutex<Store>>) -> Result<(), String> {
    let path = path(&store);
    file::create_if_missing(&path)?;
    crate::outside::open(&path).map_err(|error| format!("Cannot open {}: {error}. Open it in your editor instead.", path.display()))
}

/// Tells every window `keybindings-changed` whenever keybindings.json changes on disk, as long as the app runs.
pub fn start(app: &AppHandle) {
    let path = path(&app.state::<Mutex<Store>>());
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("keybindings".into()).spawn(move || {
        let mut watch = file::Watch::new(&path);
        loop {
            std::thread::sleep(file::POLL);
            if watch.changed(&path) {
                let _ = app.emit("keybindings-changed", ());
            }
        }
    });
    if let Err(error) = spawned {
        eprintln!("ade: keybindings.json is not watched, so a change made by hand applies when the window gets the focus: {error}");
    }
}
