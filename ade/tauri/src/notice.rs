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

/// Posts a notice whose click opens `target`.
pub fn show(app: &AppHandle, target: &Opened, title: &str, body: &str) -> Result<(), String> {
    imp::show(app, key(target).ok_or("Only a session has notifications.")?, title, body)
}

#[cfg(windows)]
pub use imp::{close, stop};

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

    pub fn show(app: &AppHandle, key: String, title: &str, body: &str) -> Result<(), String> {
        app.notification().builder().title(title).body(body).extra("open", key).show().map_err(|error| error.to_string())
    }
}

/// Toasts of our own: the plugin's leave the screen after a few seconds, and Windows drops a click on one that did. Ours
/// stay until they are answered, so a session has one at a time and reading it takes that away, as T3 Code's
/// `ThreadNotificationCoordinator` does at 3f4e5a2.
#[cfg(windows)]
mod imp {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use tauri::AppHandle;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier};
    use windows::core::HSTRING;

    static SHOWN: Mutex<BTreeMap<String, (ToastNotifier, ToastNotification)>> = Mutex::new(BTreeMap::new());

    pub fn start(_app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }

    pub fn show(app: &AppHandle, key: String, title: &str, body: &str) -> Result<(), String> {
        let config = app.config();
        let id = &config.identifier;
        // Windows shows no toast of a program without a shortcut in the Start menu until this names it.
        windows_registry::CURRENT_USER
            .create(format!(r"Software\Classes\AppUserModelId\{id}"))
            .and_then(|class| class.set_string("DisplayName", config.product_name.as_deref().unwrap_or("Agent")))
            .map_err(|error| format!("Cannot register Agent's notifications: {error}"))?;
        let (app, target) = (app.clone(), key.clone());
        let toast = post(id, title, body, move || super::clicked(&app, &target)).map_err(|error| error.to_string())?;
        if let Some((notifier, old)) = SHOWN.lock().unwrap().insert(key, toast) {
            let _ = notifier.Hide(&old);
        }
        Ok(())
    }

    fn post(id: &str, title: &str, body: &str, clicked: impl Fn() + Send + 'static) -> windows::core::Result<(ToastNotifier, ToastNotification)> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(super::toast_xml(title, body)))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        toast.Activated(&TypedEventHandler::new(move |_, _| {
            clicked();
            Ok(())
        }))?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?;
        notifier.Show(&toast)?;
        Ok((notifier, toast))
    }

    /// A window shows session `id`.
    pub fn close(id: &str) {
        let mut shown = SHOWN.lock().unwrap();
        for (notifier, toast) in [format!("session:{id}"), format!("thread:{id}")].iter().filter_map(|key| shown.remove(key)) {
            let _ = notifier.Hide(&toast);
        }
    }

    /// The app quits. A click counts only while it runs.
    pub fn stop() {
        for (notifier, toast) in std::mem::take(&mut *SHOWN.lock().unwrap()).into_values() {
            let _ = notifier.Hide(&toast);
        }
    }
}

/// A silent toast that stays on screen until it is answered, which Windows allows only one with a button.
#[cfg(any(windows, test))]
fn toast_xml(title: &str, body: &str) -> String {
    let text = |raw: &str| -> String {
        raw.chars()
            .filter(|c| !c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}'))
            .map(|c| match c {
                '&' => "&amp;".into(),
                '<' => "&lt;".into(),
                '>' => "&gt;".into(),
                c => c.to_string(),
            })
            .collect()
    };
    format!(
        r#"<toast scenario="reminder"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><actions><action content="Open session" arguments="open"/></actions><audio silent="true"/></toast>"#,
        text(title),
        text(body)
    )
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
        let xml = toast_xml("</text><action> & \u{1b}[1m\n", "Finished");
        assert!(xml.contains("<text>&lt;/text&gt;&lt;action&gt; &amp; [1m</text><text>Finished</text>"), "{xml}");
        assert!(xml.starts_with(r#"<toast scenario="reminder">"#) && xml.contains("<action content="), "stays until it is answered: {xml}");
    }

    /// A click on a toast is in e2e/system-notification.e2e.ts.
    #[cfg(windows)]
    #[test]
    fn windows_reads_the_toast() {
        use windows::Data::Xml::Dom::XmlDocument;
        XmlDocument::new().unwrap().LoadXml(&windows::core::HSTRING::from(toast_xml("a & <b> \u{1b}", "Zażółć"))).unwrap();
    }
}
