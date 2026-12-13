//! System notifications, their sounds and the Dock badge. What to say comes from `session::waiting`; this only posts.

use gpui_kit::{App, SharedString, SystemNotification};

use crate::session::{Attention, Session};
use crate::store::Settings;

/// Posts `attention` for `session` with its category's sound, unless the category is off or the project muted. The
/// tag is the session id, so a click finds the session wherever it shows then, and a newer post replaces an older one.
pub fn post(session: &Session, attention: Attention, settings: &Settings, cx: &App) {
    let notifications = &settings.notifications;
    if notifications.muted_projects.iter().any(|project| project == session.meta.project()) {
        return;
    }
    let (on, sound, body) = match attention {
        Attention::NeedsYou => (notifications.needs_you, &notifications.needs_you_sound, session.doing().unwrap_or_else(|| "Needs you".into())),
        Attention::Finished if session.meta.failed => (notifications.finished, &notifications.finished_sound, "Failed".into()),
        Attention::Finished => (notifications.finished, &notifications.finished_sound, "Finished".into()),
    };
    if !on {
        return;
    }
    request_badges();
    cx.show_system_notification(SystemNotification {
        tag: SharedString::from(session.meta.id.clone()),
        title: crate::ui::sidebar::title(&session.meta).into(),
        body: body.into(),
        actions: Vec::new(),
    });
    play(sound);
}

#[cfg(all(target_os = "macos", not(test)))]
fn request_badges() {
    ade_core::badge::allow();
}

#[cfg(not(all(target_os = "macos", not(test))))]
fn request_badges() {}

#[cfg(not(test))]
fn play(sound: &str) {
    ade_core::sound::play(sound);
}

#[cfg(test)]
fn play(_: &str) {}

/// The Dock icon's badge: the count, or none at 0.
#[cfg(all(target_os = "macos", not(test)))]
pub fn set_badge(count: usize) {
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2_foundation::MainThreadMarker::new().expect("gpui runs on the main thread"));
    let label = (count > 0).then(|| objc2_foundation::NSString::from_str(&count.to_string()));
    app.dockTile().setBadgeLabel(label.as_deref());
}

#[cfg(not(all(target_os = "macos", not(test))))]
pub fn set_badge(_: usize) {}
