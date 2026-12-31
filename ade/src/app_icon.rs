//! Gives Agent the icon chosen on the appearance page: the Dock's and the app switcher's on macOS, that of every window
//! elsewhere. The page draws it, the host keeps the picture, so the next launch shows it at once.

use ade_host::shell::AppHandle as Host;
use base64::Engine as _;
use tauri::AppHandle;

/// Shows `png`, in base64, as Agent's icon from now on; none brings back the icon Agent comes with.
#[tauri::command]
pub fn set_app_icon(app: AppHandle, host: Host, png: Option<String>) -> Result<(), String> {
    let png = png.map(|text| base64::engine::general_purpose::STANDARD.decode(text)).transpose().map_err(|error| error.to_string())?;
    if ade_host::app_icon::keep(&host, png.as_deref())? {
        show(&app, png.as_deref())?;
        #[cfg(target_os = "macos")]
        ade_host::app_icon::tell_dock();
    }
    Ok(())
}

/// Shows the kept icon: as Agent starts and, off macOS, on a window made since.
pub fn restore(app: &AppHandle, host: &Host) {
    let kept = ade_host::app_icon::kept(host);
    // A bare binary has no bundle to take its Dock icon from.
    if (kept.is_some() || cfg!(target_os = "macos"))
        && let Err(error) = show(app, kept.as_deref())
    {
        eprintln!("ade: the chosen app icon is not shown: {error}");
    }
}

#[cfg(target_os = "macos")]
fn show(_: &AppHandle, png: Option<&[u8]>) -> Result<(), String> {
    use objc2::{AnyThread as _, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{NSData, NSString};

    let main = MainThreadMarker::new().ok_or("The app icon is set on the main thread only.")?;
    let image = match png {
        Some(png) => Some(NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png)).ok_or("The app icon is not a picture.")?),
        // build.rs compiles Agent.app's icon when actool is installed.
        None => option_env!("ADE_DOCK_ICON").filter(|_| !bundled()).and_then(|file| NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(file))),
    };
    // SAFETY: AppKit documents nil as the way back to the bundle's icon.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(image.as_deref()) };
    Ok(())
}

#[cfg(target_os = "macos")]
fn bundled() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"))
}

#[cfg(not(target_os = "macos"))]
fn show(app: &AppHandle, png: Option<&[u8]>) -> Result<(), String> {
    use tauri::Manager as _;
    use tauri::image::Image;

    let icon = match png {
        Some(png) => {
            let picture = image::load_from_memory(png).map_err(|error| error.to_string())?.into_rgba8();
            let (width, height) = picture.dimensions();
            Image::new_owned(picture.into_raw(), width, height)
        }
        None => app.default_window_icon().ok_or("Agent has no icon of its own.")?.clone(),
    };
    app.webview_windows().values().try_for_each(|window| window.set_icon(icon.clone())).map_err(|error| error.to_string())
}
