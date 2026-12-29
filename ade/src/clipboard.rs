//! Pictures and files on the clipboard. gpui passes both on macOS and Windows; on Linux it writes and reads text, so
//! there they go to the X server beside it.

use std::path::PathBuf;

use gpui_kit::{App, ClipboardItem, Image};

/// Kept for as long as Agent runs: what it copied is gone once this is dropped.
#[cfg(target_os = "linux")]
static OWN: std::sync::Mutex<Option<arboard::Clipboard>> = std::sync::Mutex::new(None);

#[cfg(target_os = "linux")]
fn with<T>(act: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> Result<T, arboard::Error> {
    let mut own = OWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if own.is_none() {
        *own = Some(arboard::Clipboard::new()?);
    }
    act(own.as_mut().expect("it was just made"))
}

/// Copies `text` and says whether the system took it. Only macOS can be asked: Wayland tells what is on the clipboard
/// later, and on Windows another program may be reading it.
pub fn copy(text: impl Into<String>, cx: &App) -> bool {
    let text = text.into();
    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
    !cfg!(target_os = "macos") || text.is_empty() || cx.read_from_clipboard().and_then(|item| item.text()).is_some_and(|now| now == text)
}

pub fn copy_image(image: &Image, cx: &mut App) {
    #[cfg(target_os = "linux")]
    if let Ok(picture) = gpui_kit::load_in_srgb(image.bytes()) {
        let picture = picture.into_rgba8();
        let (width, height) = (picture.width() as usize, picture.height() as usize);
        match with(|own| own.set_image(arboard::ImageData { width, height, bytes: picture.into_raw().into() })) {
            Ok(()) => return,
            Err(error) => eprintln!("ade: the picture was not copied: {error}"),
        }
    }
    cx.write_to_clipboard(ClipboardItem::new_image(image));
}

/// Copies a file as a file manager does, for the end to end tests.
#[cfg(all(feature = "driver", target_os = "linux"))]
pub fn copy_file(path: &str) {
    if let Err(error) = with(|own| own.set().file_list(&[path])) {
        eprintln!("ade: the file {path} was not copied: {error}");
    }
}

/// The files a file manager copied, of which gpui knows the names alone. Elsewhere they are in gpui's own item.
pub fn files() -> Vec<PathBuf> {
    #[cfg(all(target_os = "linux", not(test)))]
    return with(|own| own.get().file_list()).unwrap_or_default();
    #[cfg(not(all(target_os = "linux", not(test))))]
    Vec::new()
}
