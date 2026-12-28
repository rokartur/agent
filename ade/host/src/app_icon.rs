//! The icon the user chose for Agent in Settings, kept as a PNG: the next launch shows it again and, on macOS,
//! `dock-tile/DockTile.m` shows it in the Dock while Agent is closed.

use std::path::PathBuf;
use std::sync::Mutex;

use ade_core::store::Store;

use crate::shell::AppHandle;

const FILE: &str = "app-icon.png";
/// Tells the plug-in that the file changed.
#[cfg(target_os = "macos")]
const CHANGED: &str = "com.rokartur.agent.app-icon";

fn file(app: &AppHandle) -> PathBuf {
    app.state::<Mutex<Store>>().lock().unwrap().root.join(FILE)
}

/// The icon kept by the last choice; none is the icon Agent comes with.
pub fn kept(app: &AppHandle) -> Option<Vec<u8>> {
    std::fs::read(file(app)).ok()
}

/// Keeps `png` as Agent's icon from now on; none brings back the icon Agent comes with. Whether that changed anything:
/// the window sends its icon at every start, and mostly that is the one kept already.
pub fn keep(app: &AppHandle, png: Option<&[u8]>) -> Result<bool, String> {
    let file = file(app);
    // A file that cannot be read is still one to remove.
    if std::fs::read(&file).ok().as_deref() == png && (png.is_some() || !file.exists()) {
        return Ok(false);
    }
    match png {
        Some(png) => crate::themes::replace(&file, png)?,
        None => std::fs::remove_file(&file).map_err(|error| error.to_string())?,
    }
    Ok(true)
}

/// Has the plug-in read the kept file again.
#[cfg(target_os = "macos")]
pub fn tell_dock() {
    let name = objc2_foundation::NSString::from_str(CHANGED);
    // SAFETY: no user info, so nothing of a wrong type in it.
    unsafe { objc2_foundation::NSDistributedNotificationCenter::defaultCenter().postNotificationName_object_userInfo_deliverImmediately(&name, None, None, true) };
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn the_dock_plug_in_reads_the_kept_file_and_hears_its_change() {
    let plugin = include_str!("../../dock-tile/DockTile.m");
    assert!(plugin.contains(&format!("@\".agents/app/{FILE}\"")));
    assert!(plugin.contains(&format!("name:@\"{CHANGED}\"")));
}
