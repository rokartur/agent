//! The system's settings for less motion and more contrast.

use gpui_kit::App;

/// Sets the app's reduced motion from the system's now and on each change of it; kit spinners, shimmers and
/// transitions then rest on one frame.
pub fn follow_reduced_motion(cx: &mut App) {
    if ade_host::harness() && std::env::var_os("ADE_REDUCED_MOTION").is_some() {
        return cx.set_reduce_motion(true);
    }
    cx.set_reduce_motion(system_reduces_motion());
    {
        let (changed, changes) = async_channel::unbounded();
        #[cfg(target_os = "macos")]
        observe_display_options(changed);
        #[cfg(windows)]
        ade_core::windows::observe_animation_setting(changed);
        #[cfg(target_os = "linux")]
        gpui_kit::AppContext::background_spawn(cx, portal::observe(changed)).detach();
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

/// A contrast theme is on.
#[cfg(windows)]
pub fn more_contrast() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut theme = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    // SAFETY: Windows fills the structure, which says its size.
    let read = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, theme.cbSize, Some((&raw mut theme).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    read.is_ok() && theme.dwFlags.contains(HCF_HIGHCONTRASTON)
}

#[cfg(windows)]
use ade_core::windows::reduces_motion as system_reduces_motion;

#[cfg(target_os = "linux")]
use portal::reduces_motion as system_reduces_motion;
/// The desktop asks for more contrast.
#[cfg(target_os = "linux")]
pub use portal::more_contrast;

/// The desktop's settings, which its portal tells later than the first window needs them: a change follows then.
#[cfg(target_os = "linux")]
mod portal {
    use std::sync::atomic::{AtomicBool, Ordering};

    use ashpd::desktop::settings::{Contrast, ReducedMotion, Settings};

    static MOTION: AtomicBool = AtomicBool::new(false);
    static CONTRAST: AtomicBool = AtomicBool::new(false);

    pub fn reduces_motion() -> bool {
        MOTION.load(Ordering::Relaxed)
    }

    pub fn more_contrast() -> bool {
        CONTRAST.load(Ordering::Relaxed)
    }

    pub async fn observe(changed: async_channel::Sender<()>) {
        use futures_lite::StreamExt as _;
        let Ok(settings) = Settings::new().await else { return };
        let mut changes = settings.receive_setting_changed().await.ok();
        loop {
            // An older portal does not know the first; GNOME's own setting is behind it.
            let motion = match settings.reduced_motion().await {
                Ok(motion) => motion == ReducedMotion::ReducedMotion,
                Err(_) => settings.read::<bool>("org.gnome.desktop.interface", "enable-animations").await.is_ok_and(|animates| !animates),
            };
            let contrast = settings.contrast().await.is_ok_and(|contrast| contrast == Contrast::High);
            if (MOTION.swap(motion, Ordering::Relaxed), CONTRAST.swap(contrast, Ordering::Relaxed)) != (motion, contrast) {
                let _ = changed.try_send(());
            }
            let Some(changes) = &mut changes else { return };
            if changes.next().await.is_none() {
                return;
            }
        }
    }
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
