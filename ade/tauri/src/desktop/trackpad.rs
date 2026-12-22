//! CEF exposes wheel deltas to the page but not the boundaries of a two-finger scroll.
//! Forward AppKit's physical phases. Momentum after release belongs to the old gesture.
const BEGAN: usize = 1;
const ENDED: usize = 1 << 3;
const CANCELLED: usize = 1 << 4;

fn marker(phase: usize) -> Option<(&'static str, bool)> {
    if phase & (ENDED | CANCELLED) != 0 {
        Some(("trackpad-scroll-end", phase & CANCELLED != 0))
    } else if phase & BEGAN != 0 {
        Some(("trackpad-scroll-begin", false))
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
pub fn watch(app: &tauri::AppHandle) {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use tauri::Emitter;

    const SCROLL_WHEEL: u64 = 1 << 22;
    let app = app.clone();
    let monitor = RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
        // SAFETY: the local monitor only receives NSEvent instances of type scrollWheel.
        let phase: usize = unsafe { msg_send![event, phase] };
        if let Some((name, cancelled)) = marker(phase) {
            let _ = app.emit_to("main", name, cancelled);
        }
        event
    });
    // SAFETY: installed once on the main thread. AppKit copies the block, keeping it
    // for the process lifetime. The unmodified event still reaches its original view.
    let _: *mut AnyObject = unsafe { msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: SCROLL_WHEEL, handler: &*monitor] };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_physical_gesture_boundaries_reach_the_main_page() {
        assert_eq!(marker(BEGAN), Some(("trackpad-scroll-begin", false)));
        assert_eq!(marker(ENDED), Some(("trackpad-scroll-end", false)));
        assert_eq!(marker(CANCELLED), Some(("trackpad-scroll-end", true)));
        // No physical phase (a mouse wheel or inertia), stationary, changed, mayBegin.
        for phase in [0, 2, 4, 32] {
            assert_eq!(marker(phase), None);
        }
    }
}
