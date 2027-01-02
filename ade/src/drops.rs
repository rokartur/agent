//! The paths of files dropped on the page or copied for it in a file manager. Its DOM events name no paths.

use tauri::WebviewWindow;

/// What `copied_files` last told the page: `copied_file` reads nothing else.
static COPIED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The files on the clipboard. Not async: AppKit and GTK stay on the main thread.
#[tauri::command]
pub fn copied_files() -> Vec<String> {
    let files = on_clipboard();
    COPIED.lock().unwrap().clone_from(&files);
    files
}

/// The bytes of one of the files `copied_files` told of.
#[tauri::command]
pub async fn copied_file(path: String) -> Result<tauri::ipc::Response, String> {
    let copied = COPIED.lock().unwrap().clone();
    read_copied(&copied, &path).map(tauri::ipc::Response::new)
}

/// One byte over the page's limit for a file (`media.ts`), so the page still refuses a larger one by its size.
const READ_LIMIT: u64 = 50 * 1024 * 1024 + 1;

fn read_copied(copied: &[String], path: &str) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    if !copied.iter().any(|file| file == path) || !std::path::Path::new(path).is_file() {
        return Err("This file is not on the clipboard.".into());
    }
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(READ_LIMIT).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes)
}

/// The files of the drop the page handles now.
#[cfg(target_os = "macos")]
#[tauri::command]
pub fn dropped_files() -> Vec<String> {
    // SAFETY: a constant of AppKit.
    files_of(&objc2_app_kit::NSPasteboard::pasteboardWithName(unsafe { objc2_app_kit::NSPasteboardNameDrag }))
}

#[cfg(target_os = "macos")]
fn on_clipboard() -> Vec<String> {
    files_of(&objc2_app_kit::NSPasteboard::generalPasteboard())
}

#[cfg(target_os = "macos")]
pub fn files_of(board: &objc2_app_kit::NSPasteboard) -> Vec<String> {
    use objc2::ClassType as _;
    use objc2_foundation::{NSArray, NSURL};

    // SAFETY: AppKit's own class to read.
    let found = unsafe { board.readObjectsForClasses_options(&NSArray::from_slice(&[NSURL::class()]), None) };
    let paths = found.iter().flat_map(|found| found.iter()).filter_map(|item| {
        let url = item.downcast::<NSURL>().ok().filter(|url| url.isFileURL())?;
        Some(url.filePathURL()?.path()?.to_string())
    });
    paths.collect()
}

#[cfg(target_os = "macos")]
pub fn follow(_: &WebviewWindow) {}

#[cfg(not(target_os = "macos"))]
static DROPPED: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);

/// The files of the drop the page handles now. The web view tells of them beside the DOM event, a moment later at most.
#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub async fn dropped_files() -> Vec<String> {
    for _ in 0..50 {
        if let Some(files) = DROPPED.lock().unwrap().take() {
            return files;
        }
        async_io::Timer::after(std::time::Duration::from_millis(10)).await;
    }
    Vec::new()
}

/// File managers put them there as `text/uri-list`.
#[cfg(target_os = "linux")]
fn on_clipboard() -> Vec<String> {
    paths_of(&gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).wait_for_uris())
}

#[cfg(target_os = "linux")]
fn paths_of(uris: &[gtk::glib::GString]) -> Vec<String> {
    uris.iter().filter_map(|uri| url::Url::parse(uri).ok()?.to_file_path().ok()).map(|path| path.to_string_lossy().into_owned()).collect()
}

#[cfg(windows)]
fn on_clipboard() -> Vec<String> {
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    // SAFETY: the clipboard stays open for as long as its list of files is read, and each name fits its buffer.
    unsafe {
        if OpenClipboard(None).is_err() {
            return Vec::new();
        }
        let files = GetClipboardData(CF_HDROP.0.into()).map(|list| {
            let list = HDROP(list.0);
            let name = |at| {
                let mut name = vec![0; DragQueryFileW(list, at, None) as usize + 1];
                let length = DragQueryFileW(list, at, Some(&mut name));
                String::from_utf16_lossy(&name[..length as usize])
            };
            (0..DragQueryFileW(list, u32::MAX, None)).map(name).collect()
        });
        let _ = CloseClipboard();
        files.unwrap_or_default()
    }
}

#[cfg(target_os = "linux")]
pub fn follow(window: &WebviewWindow) {
    use gtk::prelude::WidgetExt as _;
    let followed = window.with_webview(|webview| {
        let Some(webview) = webview.downcast_ref::<tauri_runtime_wry::Webview>() else { return };
        webview.inner().connect_drag_data_received(|_, _, _, _, data, _, _| {
            let files = paths_of(&data.uris());
            if !files.is_empty() {
                *DROPPED.lock().unwrap() = Some(files);
            }
        });
    });
    if let Err(error) = followed {
        eprintln!("ade: dropped files have no paths: {error}");
    }
}

/// Hands the dropped files to `follow`, which reads their paths: WebView2 gives them only this way.
#[cfg(windows)]
pub const SCRIPT: &str = r#"addEventListener("drop", (event) => {
  const files = event.dataTransfer?.files;
  if (files?.length) window.chrome.webview.postMessageWithAdditionalObjects("ade-dropped-files", files);
}, true);"#;

#[cfg(windows)]
pub fn follow(window: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs2};
    use webview2_com::{WebMessageReceivedEventHandler, take_pwstr};
    use windows::core::{Interface as _, PWSTR};

    let followed = window.with_webview(|webview| {
        let Some(webview) = webview.downcast_ref::<tauri_runtime_wry::Webview>() else { return };
        let told = WebMessageReceivedEventHandler::create(Box::new(|_, message| {
            // SAFETY: on the web view's own thread, with the message it hands over.
            unsafe {
                let Some(message) = message.and_then(|message| message.cast::<ICoreWebView2WebMessageReceivedEventArgs2>().ok()) else { return Ok(()) };
                let Ok(objects) = message.AdditionalObjects() else { return Ok(()) };
                let mut count = 0;
                objects.Count(&mut count)?;
                let mut files = Vec::new();
                for at in 0..count {
                    let mut path = PWSTR::null();
                    objects.GetValueAtIndex(at)?.cast::<ICoreWebView2File>()?.Path(&mut path)?;
                    files.push(take_pwstr(path));
                }
                if !files.is_empty() {
                    *DROPPED.lock().unwrap() = Some(files);
                }
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: on the web view's own thread.
        if let Err(error) = unsafe { webview.controller().CoreWebView2().and_then(|view| view.add_WebMessageReceived(&told, &mut token)) } {
            eprintln!("ade: dropped files have no paths: {error}");
        }
    });
    if let Err(error) = followed {
        eprintln!("ade: dropped files have no paths: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::read_copied;

    #[test]
    fn the_page_reads_only_files_it_was_told_of() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("notes.txt");
        std::fs::write(&file, "abc").unwrap();
        let (folder, file) = (folder.path().to_string_lossy().into_owned(), file.to_string_lossy().into_owned());
        assert_eq!(read_copied(&[folder.clone(), file.clone()], &file).unwrap(), b"abc");
        assert!(read_copied(std::slice::from_ref(&folder), &file).is_err());
        assert!(read_copied(std::slice::from_ref(&folder), &folder).is_err());
    }
}
