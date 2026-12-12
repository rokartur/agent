//! The system's reduced motion setting and screen reader announcements.

use gpui_kit::{App, Window};

/// Sets the app's reduced motion from the system's now and on each change of it; kit spinners, shimmers and
/// transitions then rest on one frame.
pub fn follow_reduced_motion(cx: &mut App) {
    cx.set_reduce_motion(system_reduces_motion());
    #[cfg(any(target_os = "macos", windows))]
    {
        let (changed, changes) = async_channel::unbounded();
        #[cfg(target_os = "macos")]
        observe_display_options(changed);
        #[cfg(windows)]
        crate::windows::observe_animation_setting(changed);
        cx.spawn(async move |cx| {
            while changes.recv().await.is_ok() {
                cx.update(|cx| cx.set_reduce_motion(system_reduces_motion()));
            }
        })
        .detach();
    }
}

#[cfg(target_os = "macos")]
fn system_reduces_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(windows)]
use crate::windows::reduces_motion as system_reduces_motion;

/// shortcut: macOS and Windows only; read GNOME's animation setting once ADE ships on Linux.
#[cfg(not(any(target_os = "macos", windows)))]
fn system_reduces_motion() -> bool {
    false
}

/// Sends `()` on each change of the accessibility display options, reduced motion among them.
#[cfg(target_os = "macos")]
fn observe_display_options(changed: async_channel::Sender<()>) {
    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<objc2_foundation::NSNotification>| {
        let _ = changed.try_send(());
    });
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // The block only sends on a channel, so it is sound on whatever thread the center calls it.
    let observer = unsafe { center.addObserverForName_object_queue_usingBlock(Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification), None, None, &block) };
    // Observed for the app's whole life, so the registration is never removed.
    std::mem::forget(observer);
}

/// Has VoiceOver say `text` without moving its cursor.
#[cfg(target_os = "macos")]
pub fn announce(text: &str, _: &Window) {
    use objc2_app_kit::{NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification, NSAccessibilityPostNotificationWithUserInfo, NSApplication};
    use objc2_foundation::{MainThreadMarker, NSDictionary, NSString};
    // gpui tests run off the main thread, with no app to speak for.
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(main_thread);
    let text = NSString::from_str(text);
    let info = NSDictionary::from_slices(&[unsafe { NSAccessibilityAnnouncementKey }], &[&*text as &objc2::runtime::AnyObject]);
    unsafe { NSAccessibilityPostNotificationWithUserInfo(&app, NSAccessibilityAnnouncementRequestedNotification, Some(&info)) };
}

/// Has Narrator say `text` for `window` without moving its focus.
#[cfg(windows)]
pub fn announce(text: &str, window: &Window) {
    let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else { return };
    let raw_window_handle::RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    if let Err(error) = crate::windows::announce(handle.hwnd.get() as _, text) {
        eprintln!("ade: cannot announce {text:?}: {error}");
    }
}

/// shortcut: macOS and Windows only; post through AT-SPI once ADE ships on Linux.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn announce(_: &str, _: &Window) {}
