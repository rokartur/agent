//! Pictures of a window on Linux, whose renderer cannot read its frame back: X11 gives what the window shows.

use gpui_kit::{Result, Window};
use image::RgbaImage;
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};

/// Mesa's software Vulkan hands a frame to the server from a thread of its own.
const ON_SCREEN: std::time::Duration = std::time::Duration::from_millis(50);

pub fn of(window: &Window) -> Result<RgbaImage> {
    let id = match HasWindowHandle::window_handle(window)?.as_raw() {
        RawWindowHandle::Xlib(own) => own.window as u32,
        RawWindowHandle::Xcb(own) => own.window.get(),
        _ => return Err(std::io::Error::other("only an X11 window can be read").into()),
    };
    std::thread::sleep(ON_SCREEN);
    let (x, _) = x11rb::connect(None)?;
    let size = x.get_geometry(id)?.reply()?;
    let mut pixels = x.get_image(ImageFormat::Z_PIXMAP, id, 0, 0, size.width, size.height, !0)?.reply()?.data;
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    RgbaImage::from_raw(size.width.into(), size.height.into(), pixels).ok_or_else(|| std::io::Error::other("the picture is not 32 bits a pixel").into())
}
