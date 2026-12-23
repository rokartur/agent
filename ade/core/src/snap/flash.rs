//! A brief cue over the window just captured. Never take focus, intercept
//! clicks, or leave a window on screen when the capture command returns.
#[cfg(target_os = "macos")]
use objc2_core_foundation::CGRect;

#[cfg(target_os = "macos")]
pub(super) fn bounds(id: u32) -> Option<CGRect> {
    use objc2_core_foundation::{CFDictionary, CFString, CFType};
    use objc2_core_graphics::{CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowBounds};
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, id)?;
    // SAFETY: Each element is a dictionary with string keys provided by CoreGraphics.
    let list = unsafe { list.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    let info = list.iter().next()?;
    // SAFETY: kCGWindowBounds is CoreGraphics' constant dictionary key.
    let value = info.get(unsafe { kCGWindowBounds })?.downcast::<CFDictionary>().ok()?;
    let mut rect = CGRect::default();
    // SAFETY: A CGWindowBounds dictionary is a CGRect representation. The output is writable.
    unsafe { CGRectMakeWithDictionaryRepresentation(Some(&value), &mut rect) }.then_some(rect)
}

#[cfg(target_os = "macos")]
pub fn flash(id: u32) {
    use objc2::{MainThreadMarker, MainThreadOnly, msg_send, runtime::AnyObject, sel};
    use objc2_app_kit::{NSBackingStoreType, NSColor, NSFloatingWindowLevel, NSPanel, NSScreen, NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowStyleMask};
    let Some(main) = MainThreadMarker::new() else { return };
    let Some(mut rect) = bounds(id) else { return };
    let screens = NSScreen::screens(main);
    let Some(primary) = screens.firstObject() else { return };
    rect.origin.y = primary.frame().size.height - rect.origin.y - rect.size.height;
    if !rect.origin.y.is_finite() || !rect.origin.x.is_finite() || rect.size.width <= 0. || rect.size.height <= 0. {
        return;
    }
    let panel =
        NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(main), rect, NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel, NSBackingStoreType::Buffered, false);
    // SAFETY: ARC owns this panel and releases it after the scheduled orderOut:.
    unsafe {
        panel.setReleasedWhenClosed(false);
    }
    panel.setHidesOnDeactivate(false);
    panel.setIgnoresMouseEvents(true);
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    panel.setHasShadow(false);
    panel.setLevel(NSFloatingWindowLevel);
    panel.setCollectionBehavior(NSWindowCollectionBehavior::Transient | NSWindowCollectionBehavior::IgnoresCycle);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::whiteColor()));
    panel.setAlphaValue(0.16);
    panel.orderFrontRegardless();
    // SAFETY: orderOut: accepts a nil sender. The main run loop retains the
    // receiver through delivery, so no UI object crosses a thread boundary.
    unsafe {
        let _: () = msg_send![&*panel,performSelector: sel!(orderOut:), withObject: Option::<&AnyObject>::None, afterDelay: 0.135_f64];
    }
}
