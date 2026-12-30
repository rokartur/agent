//! Which window is in front on the display of the end to end tests, which has no window manager to say so: the last one
//! that opened or asked to come there.

use std::sync::Mutex;

use gpui_kit::Window;
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt as _, EventMask, MapState};

/// Open windows, the one in front last.
static STACK: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub fn is(window: &Window) -> bool {
    let own = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Xlib(own)) => own.window as u32,
        Ok(RawWindowHandle::Xcb(own)) => own.window.get(),
        _ => return false,
    };
    STACK.lock().unwrap().last() == Some(&own)
}

pub fn watch() {
    std::thread::spawn(|| {
        if let Err(error) = follow() {
            eprintln!("ade: the windows of the display cannot be followed: {error}");
        }
    });
}

fn follow() -> Result<(), Box<dyn std::error::Error>> {
    let (x, screen) = x11rb::connect(None)?;
    let root = x.setup().roots[screen].root;
    let asks = x.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
    x.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY))?.check()?;
    for window in x.query_tree(root)?.reply()?.children {
        let Ok(shown) = x.get_window_attributes(window)?.reply() else { continue };
        if shown.map_state == MapState::VIEWABLE && !shown.override_redirect {
            STACK.lock().unwrap().push(window);
        }
    }
    loop {
        let (window, open) = match x.wait_for_event()? {
            Event::MapNotify(shown) if !shown.override_redirect => (shown.window, true),
            Event::ClientMessage(asked) if asked.type_ == asks => (asked.window, true),
            Event::UnmapNotify(hidden) => (hidden.window, false),
            Event::DestroyNotify(gone) => (gone.window, false),
            _ => continue,
        };
        let mut stack = STACK.lock().unwrap();
        stack.retain(|own| *own != window);
        if open {
            stack.push(window);
        }
    }
}
