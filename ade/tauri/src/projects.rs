//! The projects page's commands (#511): the projects the sidebar lists, and one project's overrides, through
//! `ade_core::projects`.

use std::sync::Mutex;

use ade_core::projects::Form;
use ade_core::store::Store;
use serde::Serialize;
use tauri::State;

#[derive(Debug, Serialize, specta::Type)]
pub struct ProjectEntry {
    pub name: String,
    pub path: String,
}

#[tauri::command]
pub fn projects(store: State<Mutex<Store>>) -> Vec<ProjectEntry> {
    ade_core::projects::named(&store.lock().unwrap()).into_iter().map(|(name, path)| ProjectEntry { name, path }).collect()
}

/// The folders the user hid, also those only bots have.
#[tauri::command]
pub fn hidden_projects(store: State<Mutex<Store>>) -> Vec<String> {
    store.lock().unwrap().settings(None).hidden_projects
}

#[tauri::command]
pub fn project_form(store: State<Mutex<Store>>, path: String) -> Form {
    ade_core::projects::form(&store.lock().unwrap(), &path)
}

/// Adds folder `path` as a project with no session; its path as stored, which the page then shows.
#[tauri::command]
pub fn add_project(store: State<Mutex<Store>>, path: String) -> Result<String, String> {
    // Not canonicalize: on Windows it gives a \\?\ path, which matches no session's folder.
    let folder = std::path::Path::new(path.trim());
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(format!("{} is not a folder's full path", folder.display()));
    }
    let folder = folder.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    ade_core::projects::add(&mut store.lock().unwrap(), &folder)?;
    Ok(folder)
}

/// Writes project `path`'s name (`field` None) or the override of its field `field`; empty text removes it. Whether
/// anything was written.
#[tauri::command]
pub fn save_project_field(store: State<Mutex<Store>>, path: String, field: Option<u32>, text: String) -> Result<bool, String> {
    if field.is_some_and(|field| field as usize >= ade_core::projects::FIELDS.len()) {
        return Err(format!("No project field {field:?}"));
    }
    ade_core::projects::save(&mut store.lock().unwrap(), &path, field.map(|field| field as usize), &text)
}
