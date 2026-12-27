//! The native folder chooser behind Add project's "Open in Finder", owned by the webview that asked for it, as T3 Code's
//! desktop picker: a directory-only panel that can make a new folder and starts at the folder typed in the palette.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::shell::{Request, Window};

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
/// there) is where the chooser opens.
pub async fn project_pick_folder(webview: Window, initial_path: Option<String>) -> Result<Option<String>, String> {
    own_window(&webview)?;
    if let Some(answer) = harness_pick(std::env::args().skip(1), std::env::var_os("ADE_FAKE_PICKED_FOLDER")) {
        return Ok(answer);
    }
    let Some(_picking) = Picking::begin() else { return Ok(None) };
    pick(&webview, initial_path.as_deref().and_then(existing_folder), true).await
}

/// The end-to-end harness's answer in place of the chooser: `ADE_FAKE_PICKED_FOLDER`, a path, or empty for a cancel.
/// It counts only in the harness's own mode, a launch with `crate::HARNESS`; any
/// other launch, the user's included, gets the real chooser whatever its environment holds.
fn harness_pick(args: impl IntoIterator<Item = String>, fake: Option<std::ffi::OsString>) -> Option<Option<String>> {
    let harness = args.into_iter().any(|arg| arg == crate::HARNESS);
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

pub(crate) async fn pick_model(webview: &Window) -> Result<Option<String>, String> {
    own_window(webview)?;
    if let Some(answer) = harness_pick(std::env::args().skip(1), std::env::var_os("ADE_FAKE_PICKED_VOICE_MODEL")) {
        return Ok(answer);
    }
    let Some(_picking) = Picking::begin() else { return Ok(None) };
    pick(webview, None, false).await
}

async fn pick(window: &Window, start: Option<String>, folder: bool) -> Result<Option<String>, String> {
    let (answer, picked) = async_channel::bounded(1);
    let request = Request::Pick { window: window.label().into(), folder, start: start.map(Into::into), answer };
    window.app_handle().request(request).map_err(|error| error.to_string())?;
    let path = picked.recv().await.map_err(|_| "The picker could not open.".to_string())??;
    Ok(path.map(|path| path.to_string_lossy().into_owned()))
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
        let harness = || vec![crate::HARNESS.to_string()];
        assert_eq!(harness_pick(Vec::new(), fake()), None, "a user's launch never reads the variable");
        assert_eq!(harness_pick(vec!["/abs".to_string()], fake()), None);
        assert_eq!(harness_pick(harness(), fake()), Some(Some(picked.to_string())));
        assert_eq!(harness_pick(harness(), Some("".into())), Some(None), "empty is a cancel");
        assert_eq!(harness_pick(harness(), None), None, "the harness without the variable opens the real chooser");
    }
}
