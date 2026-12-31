//! The application menu as the system draws it: the menu bar on macOS, a menu at the pointer elsewhere. What is in it,
//! and in which words, is the host's (`ade_host::desktop::menu`).

use std::collections::HashMap;
use std::sync::Mutex;

use ade_host::desktop;
use ade_host::desktop::menu::{Action, Item, Native};
use tauri::menu::MenuEvent;
use tauri::{AppHandle, DynRuntime, LogicalPosition, Manager as _, WebviewWindow};

use crate::shell::host;

type Menu = tauri::menu::Menu<DynRuntime>;
type MenuItem = tauri::menu::MenuItem<DynRuntime>;
type PredefinedMenuItem = tauri::menu::PredefinedMenuItem<DynRuntime>;
type Submenu = tauri::menu::Submenu<DynRuntime>;

/// The user's own keys by the name of the action, None for no key.
#[derive(Default)]
pub struct Keys(Mutex<HashMap<String, Option<String>>>);

/// The page's keys changed: the menu shows them, and with the keyboard in a web page it is the menu that takes them.
#[tauri::command]
pub fn menu_keys(app: AppHandle, kept: tauri::State<Keys>, keys: HashMap<String, Option<String>>) {
    let changed = std::mem::replace(&mut *kept.0.lock().unwrap(), keys.clone()) != keys;
    if changed {
        set(&app);
    }
}

/// Builds the menu bar anew: its language, keys or items changed.
pub fn set(app: &AppHandle) {
    // The other systems get theirs when it is asked for: set there, it would be a bar in every window.
    if !cfg!(target_os = "macos") {
        return;
    }
    if let Err(error) = build(app).and_then(|menu| app.set_menu(menu)) {
        eprintln!("ade: the application menu: {error}");
    }
}

pub fn popup(app: &AppHandle, window: &WebviewWindow, at: LogicalPosition<f64>) -> tauri::Result<()> {
    window.popup_menu_at(&build(app)?, at)
}

pub fn chosen(app: &AppHandle, event: MenuEvent) {
    let Some(action) = Action::ALL.into_iter().find(|action| event.id() == action.name()) else { return };
    #[cfg(target_os = "macos")]
    if crate::keyboard::takes(action) {
        return;
    }
    if action == Action::ToggleDevTools {
        return toggle_dev_tools(app.clone());
    }
    desktop::menu_event(&host(app), action);
}

/// Debug builds only. The page asks for it when the key reached the page and not the menu.
#[tauri::command]
#[cfg_attr(not(debug_assertions), allow(unused_variables))]
pub fn toggle_dev_tools(app: AppHandle) {
    #[cfg(debug_assertions)]
    if let Some(window) = app.get_webview_window("main") {
        if window.is_devtools_open() { window.close_devtools() } else { window.open_devtools() }
    }
}

/// The menu bar of the recovery window, where the host that knows the whole menu does not run.
#[cfg(target_os = "macos")]
pub fn set_recovery(app: &AppHandle) -> tauri::Result<()> {
    let agent = Submenu::new(app, ade_host::shell::PRODUCT, true)?;
    agent.append(&PredefinedMenuItem::quit(app, Some("Quit Agent"))?)?;
    let menu = Menu::new(app)?;
    menu.append(&agent)?;
    app.set_menu(menu).map(drop)
}

fn build(app: &AppHandle) -> tauri::Result<Menu> {
    let keys = app.state::<Keys>().0.lock().unwrap().clone();
    let menu = Menu::new(app)?;
    let tops = desktop::application_menu(&host(app));
    // The last two are Window and Help, whatever they are called in the user's language.
    let window = tops.len() - 2;
    for (at, top) in tops.into_iter().enumerate() {
        let submenu = Submenu::new(app, top.text, true)?;
        for item in top.items {
            append(app, &submenu, item, &keys)?;
        }
        menu.append(&submenu)?;
        // macOS lists the open windows in the one and puts its search field in the other.
        #[cfg(target_os = "macos")]
        if at == window {
            submenu.set_as_windows_menu_for_nsapp()?;
        } else if at > window {
            submenu.set_as_help_menu_for_nsapp()?;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (at, window);
    }
    Ok(menu)
}

fn append(app: &AppHandle, parent: &Submenu, item: Item, keys: &HashMap<String, Option<String>>) -> tauri::Result<()> {
    match item {
        Item::Separator => parent.append(&PredefinedMenuItem::separator(app)?),
        // The system's own item would end the app past the page, which has not saved yet.
        Item::Native { role: Native::Quit, text } => parent.append(&own(app, Action::Quit, &text, Some("CmdOrCtrl+Q"), keys)?),
        Item::Native { role, text } => parent.append(&native(app, role, &text)?),
        Item::Action { action, text, accelerator } => parent.append(&own(app, action, &text, accelerator, keys)?),
        Item::Label(text) => parent.append(&MenuItem::new(app, text, false, None::<&str>)?),
        Item::Submenu { text, items } => {
            let submenu = Submenu::new(app, text, true)?;
            for item in items {
                append(app, &submenu, item, keys)?;
            }
            parent.append(&submenu)
        }
    }
}

fn own(app: &AppHandle, action: Action, text: &str, usual: Option<&str>, keys: &HashMap<String, Option<String>>) -> tauri::Result<MenuItem> {
    let key = keys.get(action.name()).map_or(usual, |key| key.as_deref());
    // A key muda has no name for is still the page's.
    MenuItem::with_id(app, action.name(), text, true, key).or_else(|_| MenuItem::with_id(app, action.name(), text, true, None::<&str>))
}

fn native(app: &AppHandle, role: Native, text: &str) -> tauri::Result<PredefinedMenuItem> {
    let text = Some(text);
    match role {
        Native::About => PredefinedMenuItem::about(app, text, None),
        Native::Services => PredefinedMenuItem::services(app, text),
        Native::Hide => PredefinedMenuItem::hide(app, text),
        Native::HideOthers => PredefinedMenuItem::hide_others(app, text),
        Native::ShowAll => PredefinedMenuItem::show_all(app, text),
        Native::Quit => PredefinedMenuItem::quit(app, text),
        Native::Undo => PredefinedMenuItem::undo(app, text),
        Native::Redo => PredefinedMenuItem::redo(app, text),
        Native::Cut => PredefinedMenuItem::cut(app, text),
        Native::Copy => PredefinedMenuItem::copy(app, text),
        Native::Paste => PredefinedMenuItem::paste(app, text),
        Native::Delete => PredefinedMenuItem::delete(app, text),
        Native::SelectAll => PredefinedMenuItem::select_all(app, text),
        Native::StartSpeaking => PredefinedMenuItem::start_speaking(app, text),
        Native::StopSpeaking => PredefinedMenuItem::stop_speaking(app, text),
        Native::Minimize => PredefinedMenuItem::minimize(app, text),
        Native::Zoom => PredefinedMenuItem::zoom(app, text),
        Native::BringAllToFront => PredefinedMenuItem::bring_all_to_front(app, text),
    }
}
