//! Agent's change: a picture of a window on a platform whose renderer cannot read its frame back, Linux.

use crate::{App, Window};
use std::sync::OnceLock;

/// Reads the picture of a window from the window system.
pub type WindowReader = fn(&Window) -> anyhow::Result<image::RgbaImage>;

pub(crate) static READER: OnceLock<WindowReader> = OnceLock::new();

impl App {
    /// Has [`Window::render_to_image`] ask `read` instead of the platform's renderer.
    pub fn read_windows_with(read: WindowReader) {
        let _ = READER.set(read);
    }
}
