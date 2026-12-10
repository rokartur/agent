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

/// Asks for badges beside the alerts and sounds the kit asks for: macOS hides the Dock badge of an app that posts
/// notifications without the badge permission.
#[cfg(all(target_os = "macos", not(test)))]
fn request_badges() {
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // UserNotifications aborts outside an app bundle.
        if objc2_foundation::NSBundle::mainBundle().bundleIdentifier().is_none() {
            return;
        }
        // The kit's own calls wait on the notification service off the main thread too.
        std::thread::spawn(|| {
            let done = block2::RcBlock::new(|_: objc2::runtime::Bool, _: *mut objc2_foundation::NSError| {});
            let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge;
            UNUserNotificationCenter::currentNotificationCenter().requestAuthorizationWithOptions_completionHandler(options, &done);
        });
    });
}

#[cfg(not(all(target_os = "macos", not(test))))]
fn request_badges() {}

/// Plays through systemsoundserverd, not NSSound: NSSound opens an audio queue in ADE itself, and on an output device
/// that also has inputs (a USB audio interface) coreaudiod then asks for the microphone ADE declares for dictation.
#[cfg(all(target_os = "macos", not(test)))]
fn play(sound: &str) {
    use std::collections::HashMap;
    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn AudioServicesCreateSystemSoundID(url: *const std::ffi::c_void, id: *mut u32) -> i32;
        fn AudioServicesPlayAlertSound(id: u32);
    }
    thread_local! {
        static IDS: std::cell::RefCell<HashMap<std::path::PathBuf, u32>> = Default::default();
    }
    let Some(file) = sound_file(sound, &sound_dirs()) else { return };
    let id = IDS.with_borrow_mut(|ids| {
        if let Some(id) = ids.get(&file) {
            return Some(*id);
        }
        let url = objc2_foundation::NSURL::fileURLWithPath(&objc2_foundation::NSString::from_str(&file.to_string_lossy()));
        let mut id = 0;
        // NSURL is toll-free bridged to the CFURLRef this takes.
        let status = unsafe { AudioServicesCreateSystemSoundID(objc2::rc::Retained::as_ptr(&url).cast(), &mut id) };
        (status == 0).then(|| *ids.entry(file.clone()).or_insert(id))
    });
    if let Some(id) = id {
        unsafe { AudioServicesPlayAlertSound(id) };
    }
}

#[cfg(not(all(target_os = "macos", not(test))))]
fn play(_: &str) {}

/// Where NSSound's `soundNamed` looks for a system sound's name, in its order.
#[cfg(all(target_os = "macos", not(test)))]
fn sound_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join("Library/Sounds")).into_iter().collect();
    dirs.extend(["/Library/Sounds", "/System/Library/Sounds"].map(std::path::PathBuf::from));
    dirs
}

/// The file `sound` names: a path as it is, a name as the first file in `dirs` with that stem; none for "".
#[cfg(target_os = "macos")]
fn sound_file(sound: &str, dirs: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    if sound.is_empty() {
        return None;
    }
    if sound.contains('/') {
        return Some(sound.into());
    }
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<_> = entries.filter_map(Result::ok).map(|entry| entry.path()).filter(|path| path.file_stem().is_some_and(|stem| stem == sound)).collect();
        files.sort();
        if let Some(file) = files.into_iter().next() {
            return Some(file);
        }
    }
    None
}

/// The Dock icon's badge: the count, or none at 0.
#[cfg(all(target_os = "macos", not(test)))]
pub fn set_badge(count: usize) {
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2_foundation::MainThreadMarker::new().expect("gpui runs on the main thread"));
    let label = (count > 0).then(|| objc2_foundation::NSString::from_str(&count.to_string()));
    app.dockTile().setBadgeLabel(label.as_deref());
}

#[cfg(not(all(target_os = "macos", not(test))))]
pub fn set_badge(_: usize) {}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::path::PathBuf;

    use super::sound_file;

    #[test]
    fn a_sound_name_resolves_to_the_first_file_with_that_stem() {
        let dir = std::env::temp_dir().join(format!("ade-notify-sounds-{}", std::process::id()));
        let (user, system) = (dir.join("user"), dir.join("system"));
        for (folder, file) in [(&user, "Ping.wav"), (&system, "Ping.aiff"), (&system, "Glass.aiff")] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join(file), b"").unwrap();
        }
        let dirs = [user.clone(), system.clone()];
        assert_eq!(sound_file("Ping", &dirs), Some(user.join("Ping.wav")));
        assert_eq!(sound_file("Glass", &dirs), Some(system.join("Glass.aiff")));
        assert_eq!(sound_file("Missing", &dirs), None);
        assert_eq!(sound_file("/tmp/done.caf", &dirs), Some(PathBuf::from("/tmp/done.caf")));
        assert_eq!(sound_file("", &dirs), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
