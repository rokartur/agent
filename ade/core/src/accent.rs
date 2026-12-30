//! The OS accent color as `0xRRGGBB`, for the text selection and focus.

#[cfg(target_os = "macos")]
pub fn system() -> Option<u32> {
    use objc2_app_kit::{NSColor, NSColorSpace};
    let color = NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(rgb(color.redComponent(), color.greenComponent(), color.blueComponent()))
}

#[cfg(target_os = "windows")]
pub fn system() -> Option<u32> {
    // 0xAABBGGRR, the color Settings > Personalization > Colors shows.
    let abgr = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\DWM").ok()?.get_u32("AccentColor").ok()?;
    Some(((abgr & 0xff) << 16) | (abgr & 0xff00) | ((abgr >> 16) & 0xff))
}

/// Linux answers through the async settings portal, see `portal`.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn system() -> Option<u32> {
    None
}

#[cfg(target_os = "linux")]
pub async fn portal() -> Option<u32> {
    let color = ashpd::desktop::settings::Settings::new().await.ok()?.accent_color().await.ok()?;
    let channels = [color.red(), color.green(), color.blue()];
    // The portal reports an unset accent as channels outside 0..=1.
    channels.iter().all(|channel| (0.0..=1.0).contains(channel)).then(|| rgb(channels[0], channels[1], channels[2]))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rgb(red: f64, green: f64, blue: f64) -> u32 {
    let channel = |value: f64| (value.clamp(0., 1.) * 255.).round() as u32;
    (channel(red) << 16) | (channel(green) << 8) | channel(blue)
}
