//! The system's own drawing around the page: the window's frame, menus, dialogs and the web pages of a thread follow the
//! light or dark the interface shows.

use tauri::{AppHandle, Theme};

/// `theme` none follows the system.
#[tauri::command]
pub fn window_theme(app: AppHandle, theme: Option<Theme>) {
    app.set_theme(theme);
    crate::pages::look(&app);
}
