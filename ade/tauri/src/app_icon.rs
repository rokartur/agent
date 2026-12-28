//! The icon the user chose for Agent in Settings. The page draws it; it is kept as a PNG, which the next launch shows
//! again and, on macOS, `dock-tile/DockTile.m` shows in the Dock while Agent is closed.

use std::path::PathBuf;
use std::sync::Mutex;

use ade_core::store::Store;
use base64::Engine as _;
use tauri::{AppHandle, Manager};

const FILE: &str = "app-icon.png";
/// Tells the plug-in that the file changed.
#[cfg(target_os = "macos")]
const CHANGED: &str = "com.rokartur.agent.app-icon";

fn file(app: &AppHandle) -> PathBuf {
    app.state::<Mutex<Store>>().lock().unwrap().root.join(FILE)
}

/// Shows `png`, in base64, as Agent's icon from now on; none brings back the icon Agent comes with. A sync command runs
/// on the main thread, where AppKit takes the icon.
#[tauri::command]
pub fn set_app_icon(app: AppHandle, png: Option<String>) -> Result<(), String> {
    let png = png.map(|text| base64::engine::general_purpose::STANDARD.decode(text)).transpose().map_err(|error| error.to_string())?;
    let file = file(&app);
    // The page sends its icon at every start, and mostly that is the one shown already. A file that cannot be read is
    // still one to remove.
    if std::fs::read(&file).ok() == png && (png.is_some() || !file.exists()) {
        return Ok(());
    }
    let icon = png.as_deref().map(picture).transpose()?;
    // Kept first: if that fails, the icon from before is still both the one kept and the one shown.
    match png {
        Some(png) => crate::themes::replace(&file, &png)?,
        None => std::fs::remove_file(&file).map_err(|error| error.to_string())?,
    }
    show(&app, icon)?;
    #[cfg(target_os = "macos")]
    tell_dock();
    Ok(())
}

/// Shows the kept icon: as Agent starts and, off macOS, on a window made since.
pub fn restore(app: &AppHandle) {
    let Ok(png) = std::fs::read(file(app)) else { return };
    if let Err(error) = picture(&png).and_then(|icon| show(app, Some(icon))) {
        eprintln!("ade: the chosen app icon is not shown: {error}");
    }
}

#[cfg(target_os = "macos")]
type Picture = objc2::rc::Retained<objc2_app_kit::NSImage>;
#[cfg(not(target_os = "macos"))]
type Picture = tauri::image::Image<'static>;

#[cfg(target_os = "macos")]
fn picture(png: &[u8]) -> Result<Picture, String> {
    use objc2::AnyThread;
    let data = objc2_foundation::NSData::with_bytes(png);
    objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &data).ok_or_else(|| "The app icon is not a picture.".into())
}

#[cfg(target_os = "macos")]
fn show(_app: &AppHandle, icon: Option<Picture>) -> Result<(), String> {
    let main = objc2::MainThreadMarker::new().ok_or("The app icon is set on the main thread only.")?;
    // SAFETY: AppKit documents nil as the way back to the bundle's icon.
    unsafe { objc2_app_kit::NSApplication::sharedApplication(main).setApplicationIconImage(icon.as_deref()) };
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn show(app: &AppHandle, icon: Option<Picture>) -> Result<(), String> {
    let icon = match icon {
        Some(icon) => icon,
        None => app.default_window_icon().ok_or("Agent has no icon of its own.")?.clone(),
    };
    app.windows().values().try_for_each(|window| window.set_icon(icon.clone())).map_err(|error| error.to_string())
}

#[cfg(not(target_os = "macos"))]
fn picture(png: &[u8]) -> Result<Picture, String> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().map_err(|error| error.to_string())?;
    let mut rgba = vec![0; reader.output_buffer_size().ok_or("The app icon is too large.")?];
    let frame = reader.next_frame(&mut rgba).map_err(|error| error.to_string())?;
    if (frame.color_type, frame.bit_depth) != (png::ColorType::Rgba, png::BitDepth::Eight) {
        return Err("The app icon is not in RGBA.".into());
    }
    Ok(Picture::new_owned(rgba, frame.width, frame.height))
}

#[cfg(target_os = "macos")]
fn tell_dock() {
    let name = objc2_foundation::NSString::from_str(CHANGED);
    // SAFETY: no user info, so nothing of a wrong type in it.
    unsafe { objc2_foundation::NSDistributedNotificationCenter::defaultCenter().postNotificationName_object_userInfo_deliverImmediately(&name, None, None, true) };
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn the_dock_plug_in_reads_the_kept_file_and_hears_its_change() {
    let plugin = include_str!("../dock-tile/DockTile.m");
    assert!(plugin.contains(&format!("@\".agents/app/{FILE}\"")));
    assert!(plugin.contains(&format!("name:@\"{CHANGED}\"")));
}
