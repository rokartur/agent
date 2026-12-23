//! System notifications that open what they name. A click brings the window to the front and hands the page an `Opened`
//! item, which it resolves then: the session may have moved or gone since the notice was posted.

use tauri::AppHandle;

use crate::os::Opened;

/// What the system keeps with a notice: the text of the `Opened` item its click delivers.
fn key(opened: &Opened) -> Option<String> {
    match opened {
        Opened::Session { session } => Some(format!("session:{session}")),
        Opened::Thread { id } => Some(format!("thread:{id}")),
        Opened::Project { .. } => None,
    }
}

fn opened(key: &str) -> Option<Opened> {
    match key.split_once(':')? {
        ("session", id) => Some(Opened::Session { session: id.into() }),
        ("thread", id) => Some(Opened::Thread { id: id.into() }),
        _ => None,
    }
}

fn clicked(app: &AppHandle, key: &str) {
    if let Some(opened) = opened(key) {
        crate::desktop::raise(app);
        crate::os::deliver(app, vec![opened]);
    }
}

/// Listens for clicks. Called once, from `setup`.
pub fn start(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    imp::start(app)
}

/// What a notice says of its session.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    /// How it stands: finished, failed or waiting for the user.
    State,
    /// What its agent wrote to the user.
    Message,
}

/// Posts a notice whose click opens `target`.
pub fn show(app: &AppHandle, target: &Opened, about: About, title: &str, body: &str) -> Result<(), String> {
    imp::show(app, key(target).ok_or("Only a session has notifications.")?, about, title, body)
}

#[cfg(windows)]
pub use imp::{clear, close};

#[cfg(not(windows))]
mod imp {
    use tauri::AppHandle;
    use tauri_plugin_notification::NotificationExt;

    pub fn start(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
        let handle = app.clone();
        app.notification().on_action(move |performed| {
            let key = performed.notification().and_then(|notice| notice.extra().get("open")).and_then(|key| key.as_str());
            if let Some(key) = key.filter(|_| performed.action_id() == "tap") {
                super::clicked(&handle, key);
            }
        })?;
        Ok(())
    }

    pub fn show(app: &AppHandle, key: String, _: super::About, title: &str, body: &str) -> Result<(), String> {
        app.notification().builder().title(title).body(body).extra("open", key).show().map_err(|error| error.to_string())
    }
}

/// Toasts of our own: the plugin's leave the screen after a few seconds, and Windows drops a click on one that did. One
/// posted while the user is away stays until it is answered or the user comes back to a window of Agent, as in T3 Code's
/// `ThreadNotificationCoordinator` at 3f4e5a2. T3 Code posts none while its window is in front; ours, which people who turned
/// the in-app notices off rely on, then leaves on its own. A session has one of each `About` at a time: its turn
/// that ends right after a message must not take the message away. Reading the session takes both away.
#[cfg(windows)]
mod imp {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    use tauri::{AppHandle, Manager as _};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows::Win32::UI::WindowsAndMessaging::{EVENT_SYSTEM_FOREGROUND, SPI_GETMESSAGEDURATION, SystemParametersInfoW, WINEVENT_OUTOFCONTEXT};
    use windows::core::HSTRING;

    use super::About;

    static SHOWN: Mutex<BTreeMap<(String, About), (ToastNotifier, ToastNotification)>> = Mutex::new(BTreeMap::new());

    pub fn start(_app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
        unsafe extern "system" fn came_back(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
            clear();
        }
        // Tauri's focus event is about the frame alone: the page in it takes the keyboard as a window of its own.
        // SAFETY: Windows calls `came_back` on this thread, the one with the event loop, for windows of this process, until
        // the process ends.
        let hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(came_back), std::process::id(), 0, WINEVENT_OUTOFCONTEXT) };
        if hook.is_invalid() {
            eprintln!("Notifications will stay on screen after Agent is back in front: {}", windows::core::Error::from_thread());
        }
        Ok(())
    }

    pub fn show(app: &AppHandle, key: String, about: About, title: &str, body: &str) -> Result<(), String> {
        let config = app.config();
        let id = &config.identifier;
        // Windows shows no toast of a program without a shortcut in the Start menu until this names it.
        windows_registry::CURRENT_USER
            .create(format!(r"Software\Classes\AppUserModelId\{id}"))
            .and_then(|class| class.set_string("DisplayName", config.product_name.as_deref().unwrap_or("Agent")))
            .map_err(|error| format!("Cannot register Agent's notifications: {error}"))?;
        let away = !crate::os::in_front(app);
        let xml = super::toast_xml(title, body, away.then(|| crate::desktop::translated(app, "Open session")).as_deref());
        let (handle, target) = (app.clone(), key.clone());
        let toast = post(id, &xml, move || super::clicked(&handle, &target)).map_err(|error| error.to_string())?;
        if !away {
            leave(app, toast.clone());
        }
        let old = SHOWN.lock().unwrap().insert((key, about), toast);
        hide(old);
        // The user came back before `clear` could know this toast.
        if away && crate::os::in_front(app) {
            clear();
        }
        Ok(())
    }

    fn post(id: &str, text: &str, clicked: impl Fn() + Send + 'static) -> windows::core::Result<(ToastNotifier, ToastNotification)> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(text))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        toast.Activated(&TypedEventHandler::new(move |_, _| {
            clicked();
            Ok(())
        }))?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?;
        notifier.Show(&toast)?;
        Ok((notifier, toast))
    }

    /// Takes a toast that needs no answer off the screen when Windows does not. After one click on the text of a toast that
    /// stays, Windows 24H2 leaves those of every program there, and `ExpirationTime` does not help.
    fn leave(app: &AppHandle, (notifier, toast): (ToastNotifier, ToastNotification)) {
        let app = app.clone();
        let (left, waits) = mpsc::channel();
        let _ = toast.Dismissed(&TypedEventHandler::new(move |_, _| {
            let _ = left.send(());
            Ok(())
        }));
        // The user can ask Windows for longer than its five seconds. Twice that lets it do so itself.
        let mut seconds = 5u32;
        // SAFETY: SPI_GETMESSAGEDURATION writes one u32 to the pointer.
        let _ = unsafe { SystemParametersInfoW(SPI_GETMESSAGEDURATION, 0, Some((&raw mut seconds).cast()), Default::default()) };
        std::thread::spawn(move || {
            if waits.recv_timeout(Duration::from_secs(2 * u64::from(seconds))) == Err(mpsc::RecvTimeoutError::Timeout) {
                // Windows refuses a call from this thread about a toast the main one made.
                let _ = app.run_on_main_thread(|| hide([(notifier, toast)]));
            }
        });
    }

    /// Takes toasts off the screen. Not under the lock of `SHOWN`: a call to the system can let `came_back` in meanwhile.
    fn hide(toasts: impl IntoIterator<Item = (ToastNotifier, ToastNotification)>) {
        for (notifier, toast) in toasts {
            let _ = notifier.Hide(&toast);
        }
    }

    /// A window shows session `id`.
    pub fn close(id: &str) {
        let keys = ["session", "thread"].map(|kind| format!("{kind}:{id}"));
        let toasts: Vec<_> = SHOWN.lock().unwrap().extract_if(.., |(key, _), _| keys.contains(key)).collect();
        hide(toasts.into_iter().map(|(_, toast)| toast));
    }

    /// The user came back to Agent, or it quits: a click counts only while it runs.
    pub fn clear() {
        let toasts = std::mem::take(&mut *SHOWN.lock().unwrap());
        hide(toasts.into_values());
    }
}

/// A silent toast. With a `button` it stays on screen until it is answered, which Windows allows only one that has some.
#[cfg(any(windows, test))]
fn toast_xml(title: &str, body: &str, button: Option<&str>) -> String {
    let text = |raw: &str| -> String {
        raw.chars()
            .filter(|c| !c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}'))
            .map(|c| match c {
                '"' => "&quot;".into(),
                '&' => "&amp;".into(),
                '<' => "&lt;".into(),
                '>' => "&gt;".into(),
                c => c.to_string(),
            })
            .collect()
    };
    let (stays, actions) = match button {
        Some(button) => (r#" scenario="reminder""#, format!(r#"<actions><action content="{}" arguments="open"/></actions>"#, text(button))),
        None => ("", String::new()),
    };
    format!(r#"<toast{stays}><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual>{actions}<audio silent="true"/></toast>"#, text(title), text(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_carries_what_its_click_opens() {
        for target in [Opened::Session { session: "a:b".into() }, Opened::Thread { id: "a".into() }] {
            assert_eq!(opened(&key(&target).unwrap()), Some(target));
        }
        assert_eq!(key(&Opened::Project { dir: "/a".into() }), None);
        assert_eq!(opened("other:a"), None);
        assert_eq!(opened("a"), None);
    }

    #[test]
    fn a_session_title_cannot_change_the_toast() {
        let xml = toast_xml("</text><action> & \u{1b}[1m\n", "Finished", Some("\"Open\""));
        assert!(xml.contains("<text>&lt;/text&gt;&lt;action&gt; &amp; [1m</text><text>Finished</text>"), "{xml}");
        assert!(xml.starts_with(r#"<toast scenario="reminder">"#) && xml.contains(r#"<action content="&quot;Open&quot;" "#), "stays until it is answered: {xml}");
        let leaves = toast_xml("Title", "Finished", None);
        assert!(!leaves.contains("scenario") && !leaves.contains("<action"), "{leaves}");
    }

    /// A click on a toast is in e2e/system-notification.e2e.ts.
    #[cfg(windows)]
    #[test]
    fn windows_reads_the_toast() {
        use windows::Data::Xml::Dom::XmlDocument;
        for button in [Some("Otwórz \"sesję\""), None] {
            XmlDocument::new().unwrap().LoadXml(&windows::core::HSTRING::from(toast_xml("a & <b> \u{1b}", "Zażółć", button))).unwrap();
        }
    }
}
