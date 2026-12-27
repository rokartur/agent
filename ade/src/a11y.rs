//! The system's settings for less motion and more contrast.

use gpui_kit::App;

/// Sets the app's reduced motion from the system's now and on each change of it; kit spinners, shimmers and
/// transitions then rest on one frame.
pub fn follow_reduced_motion(cx: &mut App) {
    if ade_host::harness() && std::env::var_os("ADE_REDUCED_MOTION").is_some() {
        return cx.set_reduce_motion(true);
    }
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
                cx.update(|cx| {
                    cx.set_reduce_motion(system_reduces_motion());
                    crate::ui::appearance::refresh(cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(target_os = "macos")]
fn system_reduces_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// The system asks for more contrast, `prefers-contrast: more`.
#[cfg(target_os = "macos")]
pub fn more_contrast() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
}

/// shortcut: macOS only; read Windows' contrast themes and GNOME's setting once someone asks for them.
#[cfg(not(target_os = "macos"))]
pub fn more_contrast() -> bool {
    false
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
