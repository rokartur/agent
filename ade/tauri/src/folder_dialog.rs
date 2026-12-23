//! The native folder chooser behind Add project's "Open in Finder", owned by the webview that asked for it, as T3 Code's
//! desktop picker: a directory-only panel that can make a new folder and starts at the folder typed in the palette.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::Webview;

use crate::local_page::own_window;

/// One chooser at a time: a second request while one is open gets no folder.
static PICKING: AtomicBool = AtomicBool::new(false);

/// Frees [`PICKING`] however the pick ends, a closed window dropping its future included.
struct Picking;

impl Picking {
    fn begin() -> Option<Self> {
        if PICKING.swap(true, Ordering::SeqCst) { None } else { Some(Self) }
    }
}

impl Drop for Picking {
    fn drop(&mut self) {
        PICKING.store(false, Ordering::SeqCst);
    }
}

/// The folder the user chose, or None when they cancelled. `initial_path` (or the nearest folder above it that is
/// there) is where the chooser opens. It asks for the webview, not a "webview window": with a browser tab open the window
/// holds a second web view, and Tauri then refuses the command.
#[tauri::command]
pub async fn project_pick_folder(webview: Webview, initial_path: Option<String>) -> Result<Option<String>, String> {
    own_window(&webview)?;
    if let Some(answer) = harness_pick(std::env::args().skip(1), std::env::var_os("ADE_FAKE_PICKED_FOLDER")) {
        return Ok(answer);
    }
    let Some(_picking) = Picking::begin() else { return Ok(None) };
    pick(&webview, initial_path.as_deref().and_then(existing_folder), true).await
}

/// The end-to-end harness's answer in place of the chooser: `ADE_FAKE_PICKED_FOLDER`, a path, or empty for a cancel.
/// It counts only in the harness's own mode, a launch with `--remote-debugging-port=` that `main` opens to CDP; any
/// other launch, the user's included, gets the real chooser whatever its environment holds.
fn harness_pick(args: impl IntoIterator<Item = String>, fake: Option<std::ffi::OsString>) -> Option<Option<String>> {
    let harness = args.into_iter().any(|arg| arg.strip_prefix("--remote-debugging-port=").is_some_and(|port| port.parse::<u16>().is_ok()));
    let fake = fake.filter(|_| harness)?.to_string_lossy().into_owned();
    Some(Some(fake).filter(|folder| !folder.is_empty()))
}

/// `path`, or the nearest folder above it that is there.
fn existing_folder(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    Path::new(path).ancestors().find(|folder| folder.is_dir()).map(|folder| folder.to_string_lossy().into_owned())
}

pub(crate) async fn pick_model(webview: &Webview) -> Result<Option<String>, String> {
    own_window(webview)?;
    if let Some(answer) = harness_pick(std::env::args().skip(1), std::env::var_os("ADE_FAKE_PICKED_VOICE_MODEL")) {
        return Ok(answer);
    }
    let Some(_picking) = Picking::begin() else { return Ok(None) };
    pick(webview, None, false).await
}

// The three choosers below are the system's own. CEF's is made for uploads: its button says "Upload", it opens beside the
// folder it is given and, but on Windows, cannot make a folder.

#[cfg(target_os = "macos")]
async fn pick(webview: &Webview, start: Option<String>, folder: bool) -> Result<Option<String>, String> {
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSWindow};
    use objc2_foundation::{NSString, NSURL};
    use tauri::Manager;
    let (result, picked) = async_channel::bounded(1);
    let window = webview.window();
    let owner = window.clone();
    window
        .run_on_main_thread(move || {
            let (Some(mtm), Ok(owner)) = (objc2::MainThreadMarker::new(), owner.ns_window()) else { return };
            // SAFETY: AppKit's window of a Tauri window that `owner` keeps, on the main thread.
            let owner = unsafe { &*owner.cast::<NSWindow>() };
            let panel = NSOpenPanel::openPanel(mtm);
            panel.setCanChooseDirectories(folder);
            panel.setCanChooseFiles(!folder);
            panel.setCanCreateDirectories(folder);
            if let Some(start) = start {
                panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&start))));
            }
            let chosen = panel.clone();
            let done = block2::RcBlock::new(move |response| {
                let path = (response == NSModalResponseOK).then(|| chosen.URL()).flatten().and_then(|url| url.path());
                let _ = result.try_send(path.map(|path| path.to_string()));
            });
            panel.beginSheetModalForWindow_completionHandler(owner, &done);
        })
        .map_err(|error| error.to_string())?;
    picked.recv().await.map_err(|_| "The picker could not open.".to_string())
}

#[cfg(target_os = "linux")]
async fn pick(webview: &Webview, start: Option<String>, folder: bool) -> Result<Option<String>, String> {
    use gtk4::prelude::FileExt;
    use gtk4::{DialogError, FileDialog, gio, glib};
    use tauri::Manager;
    let (result, picked) = async_channel::bounded(1);
    let window = webview.window();
    let owner = window.clone();
    window
        .run_on_main_thread(move || {
            let chooser = FileDialog::new();
            if let Some(start) = start {
                chooser.set_initial_folder(Some(&gio::File::for_path(start)));
            }
            let done = move |answer: Result<gio::File, glib::Error>| {
                let _ = result.try_send(match answer {
                    Ok(file) => Ok(file.path().map(|path| path.to_string_lossy().into_owned())),
                    Err(error) if error.matches(DialogError::Dismissed) => Ok(None),
                    Err(error) => Err(error.to_string()),
                });
            };
            let owner = owner.gtk_window().ok();
            if folder { chooser.select_folder(owner.as_ref(), gio::Cancellable::NONE, done) } else { chooser.open(owner.as_ref(), gio::Cancellable::NONE, done) }
        })
        .map_err(|error| error.to_string())?;
    picked.recv().await.map_err(|_| "The picker could not open.".to_string())?
}

#[cfg(windows)]
async fn pick(webview: &Webview, start: Option<String>, folder: bool) -> Result<Option<String>, String> {
    let owner = webview.window().hwnd().map_err(|error| error.to_string())?.0 as isize;
    let (result, picked) = async_channel::bounded(1);
    // The dialog runs a message loop of its own, on a thread of its own.
    std::thread::Builder::new()
        .name("ade-chooser".into())
        .spawn(move || result.try_send(file_dialog(owner, start.as_deref(), folder).map_err(|error| error.to_string())))
        .map_err(|error| error.to_string())?;
    picked.recv().await.map_err(|_| "The picker could not open.".to_string())?
}

#[cfg(windows)]
fn file_dialog(owner: isize, start: Option<&str>, folder: bool) -> windows::core::Result<Option<String>> {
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
        let path = name.to_hstring().to_string_lossy();
        CoTaskMemFree(Some(name.0 as _));
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_picker_stays_closed_until_the_first_one_leaves() {
        let open = Picking::begin().unwrap();
        assert!(Picking::begin().is_none());
        assert!(Picking::begin().is_none());
        drop(open);
        assert!(Picking::begin().is_some());
    }

    #[test]
    fn the_chooser_opens_at_the_nearest_folder_that_is_there() {
        let temp = tempfile::tempdir().unwrap();
        let shown = temp.path().to_string_lossy().into_owned();
        assert_eq!(existing_folder(&format!("{shown}/not/yet")), Some(shown.clone()));
        assert_eq!(existing_folder(&shown), Some(shown));
        assert_eq!(existing_folder("  "), None);
    }

    #[test]
    fn only_the_cdp_harness_takes_a_fake_answer() {
        let picked = "/tmp/ade-t3-6517-add-project-x/picked";
        let fake = || Some(std::ffi::OsString::from(picked));
        let harness = || vec!["--remote-debugging-port=9333".to_string()];
        assert_eq!(harness_pick(Vec::new(), fake()), None, "a user's launch never reads the variable");
        assert_eq!(harness_pick(vec!["--remote-debugging-port=nope".to_string(), "/abs".to_string()], fake()), None);
        assert_eq!(harness_pick(harness(), fake()), Some(Some(picked.to_string())));
        assert_eq!(harness_pick(harness(), Some("".into())), Some(None), "empty is a cancel");
        assert_eq!(harness_pick(harness(), None), None, "the harness without the variable opens the real chooser");
    }
}
