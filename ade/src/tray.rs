//! Agent's icon in the menu bar or the system tray, there for as long as closing the window only hides it (T3 Code's
//! "Keep running in tray"). It brings the window back and quits.

use ade_host::desktop::{self, menu::Action};
use ade_host::{Leave, background};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, DynRuntime, Manager as _};

use crate::shell::host;

const ID: &str = "agent";
const OPEN: &str = "tray-open";

/// Shows the icon and follows the setting from now on.
pub fn start(app: &AppHandle) {
    let handle = app.clone();
    host(app).listen(background::EVENT, move |_| {
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || refresh(&app));
    });
    refresh(app);
}

/// The icon as the setting has it now, with its menu in the window's language. On the main thread.
pub fn refresh(app: &AppHandle) {
    let host = host(app);
    if !background::stays(&host) {
        let hidden = || app.get_webview_window("main").is_some_and(|window| !window.is_visible().unwrap_or(true));
        // Switched off from another computer, it would leave a hidden window with no way back.
        if app.remove_tray_by_id(ID).is_some() && hidden() {
            desktop::raise(&host);
        }
        return;
    }
    let shown = match app.tray_by_id(ID) {
        Some(icon) => menu(app).and_then(|menu| icon.set_menu(Some(menu))),
        None => add(app),
    };
    if let Err(error) = shown {
        eprintln!("ade: no tray icon: {error}");
    }
}

fn add(app: &AppHandle) -> tauri::Result<()> {
    let builder = TrayIconBuilder::<DynRuntime>::with_id(ID).tooltip(ade_host::shell::PRODUCT).menu(&menu(app)?).show_menu_on_left_click(false);
    #[cfg(target_os = "macos")]
    let builder = builder.icon_templated(tauri::include_image!("Icon/export/tray-template.png"));
    #[cfg(not(target_os = "macos"))]
    let builder = builder.icon(app.default_window_icon().expect("tauri.conf.json names an icon").clone());
    let builder = builder.on_menu_event(|app, event| {
        if event.id() == OPEN {
            desktop::raise(&host(app));
        }
    });
    let builder = builder.on_tray_icon_event(|icon, event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            desktop::raise(&host(icon.app_handle()));
        }
    });
    builder.build(app).map(drop)
}

/// "Quit" is the application menu's own action, with its question while agents work: `menu::chosen` hears it.
fn menu(app: &AppHandle) -> tauri::Result<Menu<DynRuntime>> {
    let (open, quit) = desktop::tray_words(&host(app));
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(app, OPEN, open, true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, Action::Quit.name(), quit, true, None::<&str>)?)?;
    Ok(menu)
}

/// What the close of the main window does. Without a way back to a hidden window it is a quit.
pub fn closing(app: &AppHandle) -> Leave {
    let host = host(app);
    match ade_host::closing(&host) {
        Leave::Hide if !reachable(app) => ade_host::quitting(&host),
        leave => leave,
    }
}

/// The Dock always brings the window back.
#[cfg(target_os = "macos")]
fn reachable(_: &AppHandle) -> bool {
    true
}

#[cfg(windows)]
fn reachable(app: &AppHandle) -> bool {
    app.tray_by_id(ID).is_some()
}

#[cfg(target_os = "linux")]
fn reachable(app: &AppHandle) -> bool {
    app.tray_by_id(ID).is_some() && answers_in_time(tray_host)
}

/// Whether `ask` says yes within a second: the window waits for it, and the session's bus may not answer.
#[cfg(any(target_os = "linux", test))]
fn answers_in_time(ask: impl FnOnce() -> bool + Send + 'static) -> bool {
    let (answer, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || answer.send(ask()));
    answered.recv_timeout(std::time::Duration::from_secs(1)).unwrap_or(false)
}

/// Whether a desktop shows tray icons now. GNOME without an extension does not.
#[cfg(target_os = "linux")]
fn tray_host() -> bool {
    use ashpd::zbus;
    let asked = async_io::block_on(async {
        let bus = zbus::Connection::session().await?;
        let watcher = zbus::Proxy::new(&bus, "org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", "org.kde.StatusNotifierWatcher").await?;
        watcher.get_property::<bool>("IsStatusNotifierHostRegistered").await
    });
    asked.unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tray_that_does_not_answer_is_none() {
        assert!(answers_in_time(|| true));
        assert!(!answers_in_time(|| false));
        assert!(!answers_in_time(|| panic!("the bus went away")));
        let (_hold, never) = std::sync::mpsc::channel::<bool>();
        assert!(!answers_in_time(move || never.recv().unwrap_or(true)));
    }
}
