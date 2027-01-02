//! What the OS hands the app: links, later launches' arguments and notification clicks become `Opened` items the window
//! takes; notifications, sounds and the unread badge go the other way.

use std::sync::Mutex;

use crate::shell::AppHandle;
use ade_core::store::{NotificationMode, Notifications, Store};
use serde::{Deserialize, Serialize};

use crate::notice::{self, About};

/// Turns off AppKit's window restoration: ADE restores its own layout, and after a crash or a kill AppKit holds the
/// next launch on a modal "reopen windows?" alert, before any window, which no test and no user expects.
#[cfg(target_os = "macos")]
pub fn skip_window_restoration() {
    let defaults = objc2_foundation::NSUserDefaults::standardUserDefaults();
    defaults.setBool_forKey(true, &objc2_foundation::NSString::from_str("ApplePersistenceIgnoreState"));
}

/// Something the OS asked the window to show. The window takes them with `take_opened` at start and on each `opened`
/// event, so one that arrives before the window is up waits here.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Opened {
    /// A directory a launch named, as an absolute path.
    Project { dir: String },
    /// A click on the notification of this session; the window finds where it shows at click time.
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

/// Queues `opened` for the window. The caller brings the window to the front when a person asked for it.
pub fn deliver(app: &AppHandle, opened: Vec<Opened>) {
    app.state::<Inbox>().0.lock().unwrap().extend(opened);
    let _ = app.emit("opened", ());
}

#[tauri::command]
pub fn take_opened(inbox: crate::shell::State<Inbox>) -> Vec<Opened> {
    std::mem::take(&mut *inbox.0.lock().unwrap())
}

/// Windows a person can select for a composer attachment, excluding ADE itself.
#[tauri::command]
pub async fn snapshot_windows() -> Result<Vec<(u32, String)>, String> {
    crate::shell::task::spawn_blocking(|| ade_core::snap::windows().into_iter().map(|window| (window.id, window.label())).collect()).await.map_err(|error| error.to_string())
}

/// Captures only a still-listed window. The draft's usual upload keeps the files selected for the prompt.
#[tauri::command]
pub async fn snapshot_window(id: u32) -> Result<Vec<(String, String)>, String> {
    use base64::Engine as _;
    crate::shell::task::spawn_blocking(move || {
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

/// What a thread's notice tells of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Happened {
    Finished,
    Failed,
    Approval,
    Question,
    Limit,
}

impl Happened {
    /// T3 Code's titles, `ThreadNotificationCoordinator.tsx` at 3f4e5a2; `menu-locales.json` has them in each language.
    fn title(self) -> &'static str {
        match self {
            Happened::Finished => "Thread completed",
            Happened::Failed => "Thread failed",
            Happened::Approval => "Approval needed",
            Happened::Question => "Input needed",
            Happened::Limit => "Usage limit reached",
        }
    }
}

fn delivery<'a>(prefs: &'a Notifications, project: &str, happened: Happened) -> Option<Delivery<'a>> {
    let finished = happened == Happened::Finished;
    if !finished && !prefs.needs_you || prefs.muted_projects.iter().any(|muted| muted == project) {
        return None;
    }
    let sound = if finished { &prefs.finished_sound } else { &prefs.needs_you_sound };
    // Without `finished` only a thread that needs the user alerts. Toasts have a setting of their own, as in T3 Code.
    let alerts = !finished || prefs.finished;
    let system = alerts && matches!(prefs.notification_mode, NotificationMode::Notifications | NotificationMode::NotificationsAndSound);
    let audible = alerts && matches!(prefs.notification_mode, NotificationMode::Sound | NotificationMode::NotificationsAndSound);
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
        if !delivery(&preferences, meta.project(), Happened::Finished).is_some_and(|plan| plan.system) {
            return;
        }
        ade_core::sidebar::title(&meta)
    };
    if let Err(error) = notice::show(app, &Opened::Session { session: id.into() }, About::Message, &title, text) {
        eprintln!("Could not post a model notification: {error}");
    }
}

/// The renderer supplies only the session and category. Resolve its current title, project and sound here.
#[tauri::command]
pub fn notify(app: AppHandle, session: String, happened: Happened) -> Result<bool, String> {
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
    let Some(plan) = delivery(&preferences, meta.project(), happened) else { return Ok(false) };
    if let Some(sound) = plan.sound {
        ade_core::sound::play(sound);
    }
    if plan.system {
        let title = crate::desktop::translated(&app, happened.title());
        let thread = ade_core::sidebar::title(&meta);
        if let Err(error) = notice::show(&app, &Opened::Session { session }, About::State, &title, &thread) {
            eprintln!("Could not post a thread notification: {error}");
        }
    }
    Ok(plan.toast)
}

/// Whether the user works in some window of Agent.
pub(crate) fn in_front(app: &AppHandle) -> bool {
    app.windows().iter().any(|window| window.status().is_ok_and(|state| state.focused))
}

/// Posts a system notification of a bot. A click opens `session`.
pub fn notify_bot(app: &AppHandle, session: &str, title: &str, body: &str) -> Result<(), String> {
    notice::show(app, &Opened::Thread { id: session.into() }, About::Message, title, body)
}

/// The unread count on the app's icon: the Dock badge on macOS, the launcher's count on Linux desktops that show one
/// (the Unity launcher API), a dot over the taskbar button on Windows. 0 clears it.
#[tauri::command]
pub fn set_badge(app: AppHandle, count: u32) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if count > 0 {
        ade_core::badge::allow();
    }
    app.request(crate::shell::Request::Badge((count > 0).then_some(count))).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_finished_turn_stays_quiet_when_a_thread_must_need_the_user() {
        let prefs = Notifications {
            notification_mode: NotificationMode::NotificationsAndSound,
            in_app_notifications_enabled: true,
            finished: false,
            finished_sound: "Glass".into(),
            needs_you_sound: "Funk".into(),
            muted_projects: vec!["/muted".into()],
            ..Notifications::default()
        };
        assert_eq!(delivery(&prefs, "/app", Happened::Finished), Some(Delivery { system: false, sound: None, toast: true }));
        for happened in [Happened::Failed, Happened::Approval, Happened::Question, Happened::Limit] {
            assert_eq!(delivery(&prefs, "/app", happened), Some(Delivery { system: true, sound: Some("Funk"), toast: true }));
            assert_eq!(delivery(&prefs, "/muted", happened), None);
        }
        let every = Notifications { finished: true, ..prefs };
        assert_eq!(delivery(&every, "/app", Happened::Finished), Some(Delivery { system: true, sound: Some("Glass"), toast: true }));
    }

    #[test]
    fn a_notice_has_its_title_in_every_language() {
        for happened in [Happened::Finished, Happened::Failed, Happened::Approval, Happened::Question, Happened::Limit] {
            for locale in ["de", "es", "fr", "ja", "ko", "pl", "pt-BR", "ru", "sv", "zh"] {
                assert_ne!(crate::desktop::menu::translated(locale, happened.title()), happened.title(), "{locale}");
            }
        }
    }
}
