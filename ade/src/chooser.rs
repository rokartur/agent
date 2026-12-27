//! The system's chooser of one folder or model file, opened over the window that asked and at the folder it was given
//! (ade_host::folder_dialog). gpui's own chooser takes no folder to start at, so this one is called directly.

use std::path::PathBuf;

use gpui_kit::{App, Window};

/// What was chosen; `None` when it was cancelled.
pub type Answer = async_channel::Sender<Result<Option<PathBuf>, String>>;

#[cfg(target_os = "macos")]
pub fn pick(start: Option<PathBuf>, folder: bool, answer: Answer, window: &Window, cx: &mut App) {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel, NSView};
    use objc2_foundation::{MainThreadMarker, NSString, NSURL};
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(RawWindowHandle::AppKit(handle)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) else { return };
    // SAFETY: the open window's own view.
    let Some(view) = (unsafe { Retained::<NSView>::retain(handle.ns_view.as_ptr().cast()) }) else { return };
    // Outside of an update: the window hears that the sheet took the keys while it opens.
    cx.spawn(async move |_| {
        let (Some(main), Some(owner)) = (MainThreadMarker::new(), view.window()) else { return };
        let panel = NSOpenPanel::openPanel(main);
        panel.setCanChooseDirectories(folder);
        panel.setCanChooseFiles(!folder);
        panel.setCanCreateDirectories(folder);
        if let Some(start) = start {
            panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&start.to_string_lossy()))));
        }
        let chosen = panel.clone();
        let done = RcBlock::new(move |pressed: NSModalResponse| {
            let path = (pressed == NSModalResponseOK).then(|| chosen.URL()).flatten().and_then(|url| url.path());
            let _ = answer.try_send(Ok(path.map(|path| PathBuf::from(path.to_string()))));
        });
        panel.beginSheetModalForWindow_completionHandler(&owner, &done);
    })
    .detach();
}

/// The desktop's own, through its portal.
// shortcut: only X11 is told the window it belongs to; Wayland needs the surface exported, which gpui does not pass on.
#[cfg(target_os = "linux")]
pub fn pick(start: Option<PathBuf>, folder: bool, answer: Answer, window: &Window, _: &mut App) {
    use ashpd::WindowIdentifier;
    use ashpd::desktop::ResponseError;
    use ashpd::desktop::file_chooser::SelectedFiles;
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let owner = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Xlib(own)) => Some(own.window),
        Ok(RawWindowHandle::Xcb(own)) => Some(own.window.get().into()),
        _ => None,
    };
    std::thread::spawn(move || {
        let picked = async_io::block_on(async {
            let request = SelectedFiles::open_file().identifier(owner.map(WindowIdentifier::from_xid)).title(if folder { "Open Folder" } else { "Open File" });
            request.modal(true).multiple(false).directory(folder).current_folder::<PathBuf>(start)?.send().await?.response()
        });
        let _ = answer.try_send(match picked {
            Ok(files) => Ok(files.uris().first().and_then(|uri| url::Url::parse(uri.as_str()).ok()).and_then(|uri| uri.to_file_path().ok())),
            Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(None),
            Err(error) => Err(error.to_string()),
        });
    });
}

#[cfg(windows)]
pub fn pick(start: Option<PathBuf>, folder: bool, answer: Answer, window: &Window, _: &mut App) {
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(RawWindowHandle::Win32(own)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) else { return };
    let owner = own.hwnd.get();
    // The dialog runs a message loop of its own, on a thread of its own.
    std::thread::spawn(move || answer.try_send(dialog(owner, start, folder).map_err(|error| error.to_string())));
}

#[cfg(windows)]
fn dialog(owner: isize, start: Option<PathBuf>, folder: bool) -> windows::core::Result<Option<PathBuf>> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
    // SAFETY: COM on this thread alone, which ends with the dialog; the name is freed once, after it is copied.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let kind = if folder { FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS } else { FOS_FORCEFILESYSTEM };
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
