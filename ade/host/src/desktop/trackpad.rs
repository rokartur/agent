//! The boundaries of a two-finger scroll, which wheel deltas alone do not tell.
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
pub fn watch(app: &crate::shell::AppHandle) {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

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
