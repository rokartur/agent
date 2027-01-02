//! Puts a file itself on the system clipboard, so a file manager or another app pastes the file and not its path.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ade_core::store::Store;
use ade_host::shell::State;
use tauri::{Manager as _, WebviewWindow};

/// A file of the session's folder, as `preview_save` takes it.
#[tauri::command]
pub async fn copy_session_file(window: WebviewWindow, store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<(), String> {
    let file = ade_host::file_preview::file_to_copy(&store, &id, path).await?;
    put(window, file).await
}

/// One of the store's attachments.
#[tauri::command]
pub async fn copy_attachment_file(window: WebviewWindow, store: State<'_, Mutex<Store>>, path: String) -> Result<(), String> {
    let file = ade_host::media::attachment_to_copy(&store, &path)?;
    put(window, file).await
}

async fn put(window: WebviewWindow, file: PathBuf) -> Result<(), String> {
    let (answer, done) = async_channel::bounded(1);
    let over = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = answer.try_send(write(&over, &file));
        })
        .map_err(|error| error.to_string())?;
    done.recv().await.map_err(|_| REFUSED.to_string())?
}

const REFUSED: &str = "The system clipboard did not take the file.";

#[cfg(target_os = "macos")]
fn write(_: &WebviewWindow, file: &Path) -> Result<(), String> {
    write_to(&objc2_app_kit::NSPasteboard::generalPasteboard(), file)
}

#[cfg(target_os = "macos")]
fn write_to(board: &objc2_app_kit::NSPasteboard, file: &Path) -> Result<(), String> {
    use objc2::runtime::ProtocolObject;
    use objc2_foundation::{NSArray, NSString, NSURL};

    let path = file.to_str().ok_or(REFUSED)?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    board.clearContents();
    if board.writeObjects(&NSArray::from_retained_slice(&[ProtocolObject::from_retained(url)])) { Ok(()) } else { Err(REFUSED.into()) }
}

/// The file's address as `text/uri-list` carries it.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn address(file: &Path) -> Result<String, String> {
    url::Url::from_file_path(file).map(String::from).map_err(|()| REFUSED.to_string())
}

/// What Nautilus puts beside the list: whether the files were copied or cut, then an address a line.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn gnome_copied(address: &str) -> String {
    format!("copy\n{address}")
}

/// GTK 3 offers the data on Wayland and on X11.
#[cfg(target_os = "linux")]
fn write(_: &WebviewWindow, file: &Path) -> Result<(), String> {
    use gtk::{TargetEntry, TargetFlags};
    const LIST: u32 = 0;
    const GNOME: u32 = 1;
    const TEXT: u32 = 2;

    let address = address(file)?;
    let name = file.to_string_lossy().into_owned();
    let targets = [("text/uri-list", LIST), ("x-special/gnome-copied-files", GNOME), ("UTF8_STRING", TEXT), ("text/plain;charset=utf-8", TEXT)]
        .map(|(target, info)| TargetEntry::new(target, TargetFlags::empty(), info));
    let taken = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_with_data(&targets, move |_, data, info| {
        match info {
            LIST => data.set_uris(&[&address]),
            TEXT => data.set_text(&name),
            _ => {
                data.set(&data.target(), 8, gnome_copied(&address).as_bytes());
                true
            }
        };
    });
    if taken { Ok(()) } else { Err(REFUSED.into()) }
}

/// A `DROPFILES` header that says the names after it are UTF-16, then the one name and the end of the list.
#[cfg(any(windows, test))]
fn hdrop(file: impl IntoIterator<Item = u16>) -> Vec<u8> {
    const HEADER: u32 = 20;
    let mut bytes = Vec::from(HEADER.to_le_bytes());
    // The drop point and whether it is outside the window: a clipboard has neither.
    bytes.extend([0; 12]);
    bytes.extend(1_u32.to_le_bytes());
    bytes.extend(file.into_iter().chain([0, 0]).flat_map(u16::to_le_bytes));
    bytes
}

#[cfg(windows)]
fn write(window: &WebviewWindow, file: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_HDROP;

    let bytes = hdrop(file.as_os_str().encode_wide());
    let refused = |_| REFUSED.to_string();
    // A clipboard opened without a window takes no data.
    let owner = HWND(window.hwnd().map_err(|error| error.to_string())?.0);
    // SAFETY: the memory has room for the bytes, and it is this function's until the clipboard takes it.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(refused)?;
        let place = GlobalLock(memory);
        if place.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(REFUSED.into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), place.cast(), bytes.len());
        let _ = GlobalUnlock(memory);
        let taken = OpenClipboard(Some(owner)).and_then(|()| {
            let taken = EmptyClipboard().and_then(|()| SetClipboardData(CF_HDROP.0.into(), Some(HANDLE(memory.0))));
            let _ = CloseClipboard();
            taken
        });
        if taken.is_err() {
            let _ = GlobalFree(Some(memory));
        }
        taken.map(drop).map_err(refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "Zażółć gęślą (1).txt";

    #[test]
    #[cfg(target_os = "macos")]
    fn the_file_itself_is_on_the_pasteboard() {
        let folder = tempfile::tempdir().unwrap();
        let file = ade_core::workspace::canonicalize(folder.path()).unwrap().join(NAME);
        std::fs::write(&file, "abc").unwrap();
        let board = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
        write_to(&board, &file).unwrap();
        let read = crate::drops::files_of(&board);
        board.clearContents();
        assert_eq!(read.iter().map(|path| std::fs::read(path).unwrap()).collect::<Vec<_>>(), [b"abc"]);
    }

    #[test]
    #[cfg(unix)]
    fn a_linux_file_manager_gets_the_address_with_its_odd_characters_escaped() {
        let address = address(&Path::new("/home/ann/my files").join(NAME)).unwrap();
        assert_eq!(address, "file:///home/ann/my%20files/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85%20(1).txt");
        assert_eq!(gnome_copied(&address), format!("copy\n{address}"));
        assert!(super::address(Path::new("relative.txt")).is_err());
    }

    #[test]
    fn windows_gets_the_whole_path_in_utf_16_and_the_end_of_the_list() {
        let path = format!("C:\\{}\\{NAME}", "długi folder\\".repeat(30));
        let bytes = hdrop(path.encode_utf16());
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!((word(0), word(16)), (20, 1), "where the names start, and that they are wide");
        let names: Vec<u16> = bytes[20..].as_chunks().0.iter().copied().map(u16::from_le_bytes).collect();
        assert_eq!(String::from_utf16(&names).unwrap(), format!("{path}\0\0"));
    }
}
