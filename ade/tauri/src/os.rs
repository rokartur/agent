//! What the OS hands the app: links, later launches' arguments and notification clicks become `Opened` items the page
//! takes; notifications, sounds and the unread badge go the other way.

use std::collections::BTreeMap;
use std::sync::Mutex;

use ade_core::store::{NotificationMode, Notifications, Store};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Window};
use tauri_plugin_notification::NotificationExt;

/// Turns off AppKit's window restoration: ADE restores its own layout, and after a crash or a kill AppKit holds the
/// next launch on a modal "reopen windows?" alert, before any window, which no test and no user expects.
#[cfg(target_os = "macos")]
pub fn skip_window_restoration() {
    let defaults = objc2_foundation::NSUserDefaults::standardUserDefaults();
    defaults.setBool_forKey(true, &objc2_foundation::NSString::from_str("ApplePersistenceIgnoreState"));
}

/// Something the OS asked the window to show. The page takes them with `take_opened` at start and on each `opened`
/// event, so one that arrives before the page loads waits here.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Opened {
    /// A directory a launch named, as an absolute path.
    Project { dir: String },
    /// A click on the notification of this session; the page finds where it shows at click time.
    Session { session: String },
    /// A click on a bot's notification.
    Thread { id: String },
}

pub struct Inbox(Mutex<Vec<Opened>>);

impl Inbox {
    pub fn new(opened: Vec<Opened>) -> Inbox {
        Inbox(Mutex::new(opened))
    }
}

/// Queues `opened` for the page and brings the window to the front: a later launch or a link asks for the app.
pub fn deliver(app: &AppHandle, opened: Vec<Opened>) {
    app.state::<Inbox>().0.lock().unwrap().extend(opened);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    let _ = app.emit("opened", ());
}

/// A click on a notification opens its session.
pub fn on_notification_click(app: &AppHandle) -> tauri_plugin_notification::Result<()> {
    let handle = app.clone();
    app.notification().on_action(move |performed| {
        if performed.action_id() != "tap" {
            return;
        }
        let Some(notification) = performed.notification() else { return };
        if let Some(session) = notification.extra().get("session").and_then(|value| value.as_str()) {
            deliver(&handle, vec![Opened::Session { session: session.to_owned() }]);
        } else if let Some(id) = BOT_SESSIONS.lock().unwrap().get(&notification.id()).cloned() {
            deliver(&handle, vec![Opened::Thread { id }]);
        }
    })
}

#[tauri::command]
pub fn take_opened(inbox: tauri::State<Inbox>) -> Vec<Opened> {
    std::mem::take(&mut *inbox.0.lock().unwrap())
}

/// Windows a person can select for a composer attachment, excluding ADE itself.
#[tauri::command]
pub async fn snapshot_windows() -> Result<Vec<(u32, String)>, String> {
    tauri::async_runtime::spawn_blocking(|| ade_core::snap::windows().into_iter().map(|window| (window.id, window.label())).collect()).await.map_err(|error| error.to_string())
}

/// Captures only a still-listed window. The draft's usual upload keeps the files selected for the prompt.
#[tauri::command]
pub async fn snapshot_window(id: u32) -> Result<Vec<(String, String)>, String> {
    use base64::Engine as _;
    tauri::async_runtime::spawn_blocking(move || {
        let target = ade_core::snap::windows().into_iter().find(|window| window.id == id).ok_or("The window has closed.")?;
        let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
        let stem = format!("snapshot-{}", ade_core::store::now_ms());
        ade_core::snap::take(&target, temp.path(), &stem)?
            .into_iter()
            .map(|path| {
                let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
                Ok((path.file_name().unwrap().to_string_lossy().into_owned(), base64::engine::general_purpose::STANDARD.encode(bytes)))
            })
            .collect()
    })
    .await
    .map_err(|error| error.to_string())?
}

#[derive(Debug, PartialEq)]
struct Delivery<'a> {
    system: bool,
    sound: Option<&'a str>,
    toast: bool,
}

fn delivery<'a>(prefs: &'a Notifications, project: &str, needs_you: bool) -> Option<Delivery<'a>> {
    let (enabled, sound) = if needs_you { (prefs.needs_you, &prefs.needs_you_sound) } else { (prefs.finished, &prefs.finished_sound) };
    if !enabled || prefs.muted_projects.iter().any(|muted| muted == project) {
        return None;
    }
    let system = matches!(prefs.notification_mode, NotificationMode::Notifications | NotificationMode::NotificationsAndSound);
    let audible = matches!(prefs.notification_mode, NotificationMode::Sound | NotificationMode::NotificationsAndSound);
    Some(Delivery { system, sound: (audible && !sound.is_empty()).then_some(sound.as_str()), toast: prefs.in_app_notifications_enabled })
}

/// Background messages share the finished notification channel. The title and
/// click destination always come from our local session, never from the model.
pub(crate) fn push_notification(app: &AppHandle, id: &str, text: &str) {
    let title = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        let Some(meta) = store.session(id).filter(|m| !m.archived && !m.private && m.remote_host().is_none()) else { return };
        let preferences = store.settings(Some(meta.project())).notifications;
        if !delivery(&preferences, meta.project(), false).is_some_and(|plan| plan.system) {
            return;
        }
        ade_core::sidebar::title(&meta)
    };
    if let Err(error) = app.notification().builder().title(title).body(text.to_owned()).extra("session", id.to_owned()).show() {
        eprintln!("Could not post a model notification: {error}");
    }
}

/// The renderer supplies only the session and category. Resolve its current title, project and sound here.
#[tauri::command]
pub fn notify(app: AppHandle, session: String, needs_you: bool) -> Result<bool, String> {
    let sessions = app.state::<crate::ipc::Sessions>();
    if sessions.is_shown(&session) {
        return Ok(false);
    }
    let (meta, preferences) = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        let Some(meta) = store.session(&session).filter(|meta| !meta.archived && !meta.private) else { return Ok(false) };
        let prefs = store.settings(Some(meta.project())).notifications;
        (meta, prefs)
    };
    let Some(plan) = delivery(&preferences, meta.project(), needs_you) else { return Ok(false) };
    if let Some(sound) = plan.sound {
        ade_core::sound::play(sound);
    }
    if plan.system {
        let body = if needs_you {
            "Needs you"
        } else if meta.failed {
            "Failed"
        } else {
            "Finished"
        };
        let title = ade_core::sidebar::title(&meta);
        if let Err(error) = app.notification().builder().title(title).body(body).extra("session", session).show() {
            eprintln!("Could not post a session notification: {error}");
        }
    }
    Ok(plan.toast)
}

/// The sessions of the bots' notifications, by the notification's id: a session's own id is text.
static BOT_SESSIONS: Mutex<BTreeMap<i32, String>> = Mutex::new(BTreeMap::new());

/// Posts a system notification of a bot. A click opens `session`; a newer one of the same session replaces it.
pub fn notify_bot(app: &AppHandle, session: &str, title: &str, body: &str) -> Result<(), String> {
    let id = {
        let mut known = BOT_SESSIONS.lock().unwrap();
        // Below zero, where no notification of `notify` is.
        let id = known.iter().find(|(_, one)| *one == session).map_or(-1 - known.len() as i32, |(id, _)| *id);
        known.insert(id, session.into());
        id
    };
    app.notification().builder().id(id).title(title).body(body).show().map_err(|error| error.to_string())
}

/// The unread count on the app's icon: the Dock badge on macOS, the launcher's count on Linux desktops that show one
/// (the Unity launcher API), a dot over the taskbar button on Windows. 0 clears it.
#[tauri::command]
pub fn set_badge(window: Window, count: u32) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if count > 0 {
        ade_core::badge::allow();
    }
    #[cfg(windows)]
    let set = window.set_overlay_icon((count > 0).then(dot));
    #[cfg(not(windows))]
    let set = window.set_badge_count((count > 0).then_some(i64::from(count)));
    set.map_err(|error| error.to_string())
}

/// A red dot for the taskbar overlay.
// shortcut: no digits, Windows draws the overlay at 16 px where a count barely reads; draw one if users ask.
#[cfg(windows)]
fn dot() -> tauri::image::Image<'static> {
    const SIZE: u32 = 16;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
            let inside = dx * dx + dy * dy <= 7.5 * 7.5;
            rgba.extend(if inside { [0xe5, 0x48, 0x4d, 0xff] } else { [0, 0, 0, 0] });
        }
    }
    tauri::image::Image::new_owned(rgba, SIZE, SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_queues_only_folders_in_the_project_inbox() {
        // A relative folder starts at the launch's directory and an absolute one stays as given, in each system's own form.
        let (cwd, absolute, joined) = if cfg!(windows) { (r"C:\home\me", r"D:\abs", r"C:\home\me\project") } else { ("/home/me", "/abs", "/home/me/project") };
        let args = ["--remote-debugging-port=9333", "agent://new?prompt=fix+it", "agent://settings", "project", absolute].map(String::from);
        let folders = crate::desktop::projects(&args, std::path::Path::new(cwd));
        assert_eq!(folders, vec![Opened::Project { dir: joined.into() }, Opened::Project { dir: absolute.into() }]);
    }
}

#[cfg(test)]
mod notification_tests {
    use super::*;

    #[test]
    fn notification_channels_are_independent_and_muting_wins() {
        let mut prefs = Notifications { finished_sound: "Glass".into(), needs_you_sound: "Funk".into(), ..Notifications::default() };
        for (mode, system, audio) in
            [(NotificationMode::Off, false, false), (NotificationMode::Sound, false, true), (NotificationMode::Notifications, true, false), (NotificationMode::NotificationsAndSound, true, true)]
        {
            prefs.notification_mode = mode;
            for toast in [true, false] {
                prefs.in_app_notifications_enabled = toast;
                for (needs, sound) in [(true, "Funk"), (false, "Glass")] {
                    assert_eq!(delivery(&prefs, "app", needs), Some(Delivery { system, sound: audio.then_some(sound), toast }));
                }
            }
        }
        prefs.muted_projects.push("app".into());
        assert_eq!(delivery(&prefs, "app", false), None);
        assert_eq!(delivery(&prefs, "app", true), None);
        prefs.finished = false;
        assert_eq!(delivery(&prefs, "other", false), None);
        prefs.needs_you_sound.clear();
        assert_eq!(delivery(&prefs, "other", true).unwrap().sound, None);
    }
}
