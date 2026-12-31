//! Whose key it was when an item of the menu bar fires. A key that a page leaves alone goes on to the menu bar, so an
//! accelerator can fire for a key typed into a browser tab's page: `Cmd+=` would zoom the tab (its own key) and then the
//! whole window (the menu's), and "Paste as Text" would paste into the app's page instead.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use ade_host::desktop::menu::Action;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{ClassType as _, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSResponder, NSView};
use objc2_web_kit::WKWebView;

/// When the app last took a key pressed with Command from its queue.
static COMMAND_KEY: Mutex<Option<Instant>> = Mutex::new(None);
/// An accelerator fires in the same turn as its key; a click comes long after the last one.
const SAME_PRESS: Duration = Duration::from_millis(150);

/// Keys a web page never gets, so that none can keep the user from leaving it: quit, close, hide, minimize, new.
const RESERVED: &str = "qwhmnt";

/// Notes each key pressed with Command before a page or the menu sees it, and lets the page have it first.
pub fn watch() {
    let noted = RcBlock::new(|event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands a local monitor the event it is about to dispatch.
        let pressed = unsafe { event.as_ref() };
        if !pressed.modifierFlags().contains(NSEventModifierFlags::Command) {
            return event.as_ptr();
        }
        *COMMAND_KEY.lock().unwrap() = Some(Instant::now());
        if offered_to_page(pressed) { std::ptr::null_mut() } else { event.as_ptr() }
    });
    // SAFETY: the block has a local monitor's signature; AppKit keeps the monitor for as long as the app runs.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &noted) };
    std::mem::forget(monitor);
}

/// wry's child views answer no to every key equivalent, so the menu would take the key unseen by the page. WebKit's own
/// answer is to ask the page and send the event again if the page left it alone, and then it says no itself.
fn offered_to_page(event: &NSEvent) -> bool {
    if event.charactersIgnoringModifiers().is_some_and(|key| RESERVED.contains(&key.to_string().to_lowercase())) {
        return false;
    }
    let Some(focused) = focused_page() else { return false };
    let Some(page) = focused.downcast_ref::<WKWebView>() else { return false };
    // SAFETY: WKWebView is the superclass of wry's view and inherits the method from NSView.
    unsafe { msg_send![super(page, WKWebView::class()), performKeyEquivalent: event] }
}

/// The items that act on a page, so it matters which page has the keyboard.
fn acts_on_a_page(action: Action) -> bool {
    matches!(action, Action::PasteAsText | Action::ZoomIn | Action::ZoomOut | Action::ZoomReset | Action::Reload | Action::ForceReload)
}

/// Whether the item is a web page's and not the menu's to carry out. A click acts on the app wherever the keyboard is.
pub fn takes(action: Action) -> bool {
    if !acts_on_a_page(action) {
        return false;
    }
    let Some(focused) = focused_page() else { return false };
    if action == Action::PasteAsText {
        // SAFETY: an editing action takes its sender, which may be nil.
        return unsafe { focused.tryToPerform_with(sel!(pasteAsPlainText:), None) };
    }
    COMMAND_KEY.lock().unwrap().is_some_and(|pressed| pressed.elapsed() < SAME_PRESS)
}

/// What has the keyboard, when it is in a web page over the key window's own.
fn focused_page() -> Option<Retained<NSResponder>> {
    let window = NSApplication::sharedApplication(objc2::MainThreadMarker::new()?).keyWindow()?;
    let focused = window.firstResponder()?;
    // The app's page is the first view of the window's content, and those over it follow.
    let content = window.contentView()?;
    let own = content.subviews().firstObject()?;
    let view = focused.downcast_ref::<NSView>()?;
    (view.isDescendantOf(&content) && !view.isDescendantOf(&own)).then(|| focused.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_items_that_act_on_a_page_ask_whose_key_it_was() {
        let on_a_page = [Action::PasteAsText, Action::ZoomIn, Action::ZoomOut, Action::ZoomReset, Action::Reload, Action::ForceReload];
        for action in Action::ALL {
            assert_eq!(acts_on_a_page(action), on_a_page.contains(&action), "{action:?}");
        }
    }
}
