//! Whose key it was when an item of the menu bar fires, on macOS. A key that a page leaves alone goes on to the menu
//! bar there, so an accelerator can fire for a key typed into a browser tab's page: `Cmd+=` would zoom the tab (its
//! own key) and then the whole window (the menu's), and "Paste as Text" would paste into the app's page instead.
//!
//! T3 Code turns the menu's shortcuts off while its preview has the keyboard (`webContents.setIgnoreMenuShortcuts`,
//! `apps/desktop/src/preview/Manager.ts` at 3f4e5a2) and pastes into the focused web contents
//! (`DesktopApplicationMenu.ts`). The CEF runtime has no such switch and tells no one which page has the keyboard, so
//! the menu's handler asks AppKit here. Off macOS there is no menu bar: the menu pops up from the app's own page.

/// Where the keyboard is, seen from one of a window's pages.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// In this page.
    Page,
    /// In another page of the same window: a browser tab's.
    Tab,
    /// In neither, or this is not the window with the keyboard.
    Nowhere,
}

/// What an item of the menu bar does once it is known where the keyboard is.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromMenuBar {
    /// What the item always does.
    Act,
    /// The paste goes into the browser tab's page.
    PasteInTab,
    /// The key was the browser tab's own: the menu leaves it alone.
    Nothing,
}

/// The items that act on a page, so the answer depends on which page has the keyboard.
#[cfg(any(target_os = "macos", test))]
pub fn acts_on_a_page(action: super::Action) -> bool {
    use super::Action;
    matches!(action, Action::PasteAsText | Action::ZoomIn | Action::ZoomOut | Action::ZoomReset | Action::Reload | Action::ForceReload)
}

/// `by_key`: a key was pressed with Command just before, so the item fired as that key's accelerator and not by a
/// click. A click acts on the app wherever the keyboard is, as T3 Code's menu does.
#[cfg(any(target_os = "macos", test))]
pub fn from_menu_bar(action: super::Action, owner: Owner, by_key: bool) -> FromMenuBar {
    match owner {
        Owner::Tab if action == super::Action::PasteAsText => FromMenuBar::PasteInTab,
        Owner::Tab if by_key && acts_on_a_page(action) => FromMenuBar::Nothing,
        _ => FromMenuBar::Act,
    }
}

#[cfg(target_os = "macos")]
pub use macos::{command_key_pressed_within, owner, watch};

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use tauri_runtime_cef::cef::{Browser, ImplBrowser, ImplBrowserHost};

    use super::Owner;

    /// AppKit's `NSEventMaskKeyDown` and `NSEventModifierFlagCommand`.
    const KEY_DOWN: u64 = 1 << 10;
    const COMMAND: usize = 1 << 20;

    /// When the app last took a key pressed with Command from its queue.
    static COMMAND_KEY: Mutex<Option<Instant>> = Mutex::new(None);

    /// Notes each key pressed with Command as the app takes it from its queue, before a page or the menu sees it.
    /// Call once, on the main thread.
    pub fn watch() {
        let noted = RcBlock::new(|event: *mut AnyObject| -> *mut AnyObject {
            // SAFETY: AppKit hands a local monitor the NSEvent it is about to dispatch.
            let flags: usize = unsafe { msg_send![event, modifierFlags] };
            if flags & COMMAND != 0 {
                *COMMAND_KEY.lock().unwrap() = Some(Instant::now());
            }
            event
        });
        // SAFETY: the mask is a key-down mask and the block has a local monitor's signature. AppKit copies the block
        // and keeps the monitor until it is removed, which is never: it is wanted for as long as the app runs.
        let _: *mut AnyObject = unsafe { msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: KEY_DOWN, handler: &*noted] };
    }

    pub fn command_key_pressed_within(limit: Duration) -> bool {
        COMMAND_KEY.lock().unwrap().is_some_and(|pressed| pressed.elapsed() < limit)
    }

    /// Where the keyboard is, seen from `browser`'s page. Call on the main thread, as a web view's callback is.
    pub fn owner(browser: &Browser) -> Owner {
        let Some(host) = browser.host() else { return Owner::Nowhere };
        let view = host.window_handle().cast::<AnyObject>();
        if view.is_null() {
            return Owner::Nowhere;
        }
        // SAFETY: CEF keeps the browser's NSView for as long as the browser, which the caller holds. Each message
        // below is one that an NSView, an NSWindow or an NSResponder answers, and no object is kept past this call.
        unsafe {
            let window: *mut AnyObject = msg_send![view, window];
            let container: *mut AnyObject = msg_send![view, superview];
            if window.is_null() || container.is_null() {
                return Owner::Nowhere;
            }
            let key: bool = msg_send![window, isKeyWindow];
            let mut responder: *mut AnyObject = msg_send![window, firstResponder];
            if !key || responder.is_null() {
                return Owner::Nowhere;
            }
            // The first responder is the window itself while no view has the keyboard.
            let in_a_view: bool = msg_send![responder, isKindOfClass: class!(NSView)];
            if !in_a_view {
                return Owner::Nowhere;
            }
            // Every page of a window is a view directly inside the same one; the keyboard is in a view below one.
            loop {
                let parent: *mut AnyObject = msg_send![responder, superview];
                if parent.is_null() {
                    return Owner::Nowhere;
                }
                if parent == container {
                    return if responder == view { Owner::Page } else { Owner::Tab };
                }
                responder = parent;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Action;
    use super::*;

    #[test]
    fn a_key_typed_into_a_browser_tab_is_not_the_menus() {
        for action in [Action::ZoomIn, Action::ZoomOut, Action::ZoomReset, Action::Reload, Action::ForceReload] {
            assert_eq!(from_menu_bar(action, Owner::Tab, true), FromMenuBar::Nothing, "{action:?}");
            // A click on the same item acts on the app, as does a key while the app's own page has the keyboard.
            assert_eq!(from_menu_bar(action, Owner::Tab, false), FromMenuBar::Act, "{action:?}");
            assert_eq!(from_menu_bar(action, Owner::Page, true), FromMenuBar::Act, "{action:?}");
            assert_eq!(from_menu_bar(action, Owner::Nowhere, true), FromMenuBar::Act, "{action:?}");
        }
    }

    #[test]
    fn paste_as_text_goes_where_the_keyboard_is() {
        assert_eq!(from_menu_bar(Action::PasteAsText, Owner::Tab, true), FromMenuBar::PasteInTab);
        assert_eq!(from_menu_bar(Action::PasteAsText, Owner::Tab, false), FromMenuBar::PasteInTab);
        assert_eq!(from_menu_bar(Action::PasteAsText, Owner::Page, true), FromMenuBar::Act);
        assert_eq!(from_menu_bar(Action::PasteAsText, Owner::Nowhere, false), FromMenuBar::Act);
    }

    #[test]
    fn an_item_that_acts_on_the_app_or_its_window_always_acts() {
        let on_a_page = [Action::PasteAsText, Action::ZoomIn, Action::ZoomOut, Action::ZoomReset, Action::Reload, Action::ForceReload];
        for action in Action::ALL {
            assert_eq!(acts_on_a_page(action), on_a_page.contains(&action), "{action:?}");
            if !on_a_page.contains(&action) {
                assert_eq!(from_menu_bar(action, Owner::Tab, true), FromMenuBar::Act, "{action:?}");
            }
        }
    }
}
