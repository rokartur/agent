//! A window that goes away while the app works on, and comes back: macOS hides the app, gpui has no such call for the
//! other systems, so theirs is made here.

use gpui_kit::Window;
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Takes `window` off the screen and the taskbar.
pub fn hide(window: &Window) {
    if !shown(window, false) {
        window.minimize_window();
    }
}

/// Puts `window` back where `hide` took it from. Bringing it to the front is gpui's part.
pub fn show(window: &Window) {
    shown(window, true);
}

/// False where the window system has no way to do it: a Wayland window only minimizes.
#[cfg(target_os = "linux")]
fn shown(window: &Window, on: bool) -> bool {
    let id = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Xlib(own)) => own.window as u32,
        Ok(RawWindowHandle::Xcb(own)) => own.window.get(),
        _ => return false,
    };
    if let Err(error) = on_x11(id, on) {
        eprintln!("ade: the window's place on the screen: {error}");
        return false;
    }
    true
}

#[cfg(target_os = "linux")]
fn on_x11(window: u32, on: bool) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, EventMask, UNMAP_NOTIFY_EVENT, UnmapNotifyEvent};
    use x11rb::wrapper::ConnectionExt as _;
    let (x, screen) = x11rb::connect(None)?;
    if on {
        x.map_window(window)?.check()?;
    } else {
        x.unmap_window(window)?.check()?;
        // ICCCM 4.1.4: this one tells the window manager that the window is withdrawn, also when it was minimized.
        let root = x.setup().roots[screen].root;
        let gone = UnmapNotifyEvent { response_type: UNMAP_NOTIFY_EVENT, sequence: 0, event: root, window, from_configure: false };
        x.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, gone)?.check()?;
    }
    // What gpui asks for next comes on a connection of its own.
    x.sync()?;
    Ok(())
}

#[cfg(windows)]
fn shown(window: &Window, on: bool) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE, SW_SHOW, ShowWindow};
    let Ok(RawWindowHandle::Win32(own)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) else { return false };
    let own = HWND(own.hwnd.get() as _);
    // SAFETY: plain calls on the app's own open window, from the thread that made it.
    unsafe {
        if IsWindowVisible(own).as_bool() != on {
            let _ = ShowWindow(own, if on { SW_SHOW } else { SW_HIDE });
        }
    }
    true
}
