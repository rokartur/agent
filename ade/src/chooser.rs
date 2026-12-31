//! The system's chooser of one folder or file, or of where to save one, opened over the window that asked and at the
//! folder it was given (ade_host::folder_dialog).

use std::path::PathBuf;

use tauri::{Manager as _, WebviewWindow};

/// What was chosen; `None` when it was cancelled.
pub type Answer = async_channel::Sender<Result<Option<PathBuf>, String>>;

pub enum Ask {
    Folder,
    File,
    /// Where to save a file, under this name to begin with.
    Save(String),
}

/// Writes `text` where the user says, in their downloads to begin with. Returns the file's name; `None` when it was
/// cancelled.
#[tauri::command]
pub async fn save_text_file(window: WebviewWindow, name: String, text: String) -> Result<Option<String>, String> {
    let start = window.path().download_dir().or_else(|_| window.path().home_dir()).ok();
    let (answer, chosen) = async_channel::bounded(1);
    let over = window.clone();
    window.run_on_main_thread(move || pick(start, Ask::Save(name), answer, &over)).map_err(|error| error.to_string())?;
    let Some(path) = chosen.recv().await.map_err(|_| "The save dialog did not open.")?? else { return Ok(None) };
    std::fs::write(&path, text).map_err(|error| error.to_string())?;
    Ok(path.file_name().map(|name| name.to_string_lossy().into_owned()))
}

#[cfg(target_os = "macos")]
pub fn pick(start: Option<PathBuf>, ask: Ask, answer: Answer, window: &WebviewWindow) {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSavePanel, NSWindow};
    use objc2_foundation::{MainThreadMarker, NSString, NSURL};

    let (Some(main), Ok(owner)) = (MainThreadMarker::new(), window.ns_window()) else { return };
    // SAFETY: the open window's own NSWindow, on the main thread.
    let Some(owner) = (unsafe { owner.cast::<NSWindow>().as_ref() }) else { return };
    let panel = if let Ask::Save(name) = ask {
        let panel = NSSavePanel::savePanel(main);
        panel.setNameFieldStringValue(&NSString::from_str(&name));
        panel
    } else {
        let folder = matches!(ask, Ask::Folder);
        let panel = NSOpenPanel::openPanel(main);
        panel.setCanChooseDirectories(folder);
        panel.setCanChooseFiles(!folder);
        panel.setCanCreateDirectories(folder);
        Retained::into_super(panel)
    };
    if let Some(start) = start {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&start.to_string_lossy()))));
    }
    let chosen = panel.clone();
    let done = RcBlock::new(move |pressed: NSModalResponse| {
        let path = (pressed == NSModalResponseOK).then(|| chosen.URL()).flatten().and_then(|url| url.path());
        let _ = answer.try_send(Ok(path.map(|path| PathBuf::from(path.to_string()))));
    });
    panel.beginSheetModalForWindow_completionHandler(owner, &done);
}

/// The desktop's own, through its portal, or GTK's where there is none.
// shortcut: only X11 is told the window it belongs to; Wayland needs the surface exported.
#[cfg(target_os = "linux")]
pub fn pick(start: Option<PathBuf>, ask: Ask, answer: Answer, window: &WebviewWindow) {
    use ashpd::WindowIdentifier;
    use ashpd::desktop::ResponseError;
    use ashpd::desktop::file_chooser::SelectedFiles;
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let owner = match window.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Xlib(own)) => Some(own.window),
        _ => None,
    };
    let app = window.app_handle().clone();
    std::thread::spawn(move || {
        let at = start.clone();
        let picked = async_io::block_on(async {
            let owner = owner.map(WindowIdentifier::from_xid);
            if let Ask::Save(name) = &ask {
                let request = SelectedFiles::save_file().identifier(owner).title("Save File").modal(true).current_name(name.as_str());
                return request.current_folder::<PathBuf>(at)?.send().await?.response();
            }
            let folder = matches!(ask, Ask::Folder);
            let request = SelectedFiles::open_file().identifier(owner).title(if folder { "Open Folder" } else { "Open File" });
            request.modal(true).multiple(false).directory(folder).current_folder::<PathBuf>(at)?.send().await?.response()
        });
        let picked = match picked {
            Ok(files) => Ok(files.uris().first().and_then(|uri| url::Url::parse(uri.as_str()).ok()).and_then(|uri| uri.to_file_path().ok())),
            Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(None),
            Err(error) => {
                eprintln!("ade: the desktop's chooser: {error}");
                let _ = app.run_on_main_thread(move || gtks(start, ask, answer));
                return;
            }
        };
        let _ = answer.try_send(picked);
    });
}

#[cfg(target_os = "linux")]
fn gtks(start: Option<PathBuf>, ask: Ask, answer: Answer) {
    use gtk::prelude::*;
    let (title, action) = match &ask {
        Ask::Folder => ("Select a Folder", gtk::FileChooserAction::SelectFolder),
        Ask::File => ("Open File", gtk::FileChooserAction::Open),
        Ask::Save(_) => ("Save File", gtk::FileChooserAction::Save),
    };
    let chooser = gtk::FileChooserNative::new(Some(title), gtk::Window::NONE, action, None, None);
    if let Some(start) = start {
        chooser.set_current_folder(start);
    }
    if let Ask::Save(name) = &ask {
        chooser.set_current_name(name);
        chooser.set_do_overwrite_confirmation(true);
    }
    // GTK does not hold a native chooser itself.
    let held = std::cell::RefCell::new(Some(chooser.clone()));
    chooser.connect_response(move |chooser, response| {
        let _ = answer.try_send(Ok(chooser.filename().filter(|_| response == gtk::ResponseType::Accept)));
        held.take();
    });
    chooser.show();
}

#[cfg(windows)]
pub fn pick(start: Option<PathBuf>, ask: Ask, answer: Answer, window: &WebviewWindow) {
    let Ok(owner) = window.hwnd() else { return };
    let owner = owner.0 as isize;
    // The dialog runs a message loop of its own, on a thread of its own.
    std::thread::spawn(move || answer.try_send(dialog(owner, start, ask).map_err(|error| error.to_string())));
}

#[cfg(windows)]
fn dialog(owner: isize, start: Option<PathBuf>, ask: Ask) -> windows::core::Result<Option<PathBuf>> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
    // SAFETY: COM on this thread alone, which ends with the dialog; the name is freed once, after it is copied.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let class = if matches!(ask, Ask::Save(_)) { &FileSaveDialog } else { &FileOpenDialog };
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        if let Ask::Save(name) = &ask {
            dialog.SetFileName(&windows::core::HSTRING::from(name))?;
        }
        let kind = if matches!(ask, Ask::Folder) { FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS } else { FOS_FORCEFILESYSTEM };
        dialog.SetOptions(dialog.GetOptions()? | kind)?;
        // Windows reads only backslashes here, and a typed path may have others.
        if let Some(start) = start.and_then(|start| std::path::absolute(start).ok())
            && let Ok(start) = SHCreateItemFromParsingName::<_, _, IShellItem>(&windows::core::HSTRING::from(start.as_path()), None)
        {
            dialog.SetFolder(&start)?;
        }
        match dialog.Show(Some(HWND(owner as _))) {
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_hstring().to_os_string();
        CoTaskMemFree(Some(name.0 as _));
        Ok(Some(path.into()))
    }
}
