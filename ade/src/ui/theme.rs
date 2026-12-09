use std::borrow::Cow;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::CursorBlink;
use gpui_kit::component::{Theme, ThemeSet};
use gpui_kit::{App, Window};

/// libadwaita's default blue, for a Linux desktop whose portal reports no accent.
const FALLBACK_ACCENT: u32 = 0x3584e4;

/// Inter 4.1 and JetBrains Mono 2.304 (OFL, licenses beside them), the families `assets/theme.json` names. GPUI picks a
/// face by weight and does not vary a variable font, so these are static faces: @rokartur/ui sets 400 and 500 only.
const FONTS: [&[u8]; 3] = [
    include_bytes!("../../assets/fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../../assets/fonts/inter/Inter-Medium.ttf"),
    include_bytes!("../../assets/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf"),
];

/// Installs the @rokartur/ui fonts and palette (`assets/theme.json`, its `styles.css` tokens in sRGB) with the system accent as
/// the text selection color, and follows the system light and dark appearance.
pub fn install(window: &mut Window, cx: &mut App) {
    cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).to_vec()).expect("the bundled fonts load");
    install_palette(system_accent().unwrap_or(FALLBACK_ACCENT), cx);
    // A caret that blinks forever redraws the composer twice a second, which alone breaks the idle CPU budget.
    Theme::update(cx, |theme| theme.cursor_blink = CursorBlink::blinking(Duration::from_millis(500)).with_idle_timeout(Duration::from_secs(10)));
    Theme::sync_system_appearance(Some(window), cx);
    // macOS resolves its accent per appearance, so it is read again on each switch.
    window
        .observe_window_appearance(|window, cx| {
            if let Some(accent) = system_accent() {
                install_palette(accent, cx);
            }
            Theme::sync_system_appearance(Some(window), cx);
        })
        .detach();
    #[cfg(target_os = "linux")]
    {
        let handle = window.window_handle();
        cx.spawn(async move |cx| {
            let Some(accent) = portal_accent().await else { return };
            let _ = handle.update(cx, |_, window, cx| {
                install_palette(accent, cx);
                Theme::sync_system_appearance(Some(window), cx);
            });
        })
        .detach();
    }
}

/// `accent` is `0xRRGGBB`; it replaces every `ACCENT` in the palette, alpha suffixes included.
fn install_palette(accent: u32, cx: &mut App) {
    let json = include_str!("../../assets/theme.json").replace("ACCENT", &format!("#{accent:06x}"));
    let set: ThemeSet = serde_json::from_str(&json).expect("assets/theme.json parses");
    let theme = Theme::global_mut(cx);
    for config in set.themes {
        if config.mode.is_dark() {
            theme.dark_theme = Rc::new(config);
        } else {
            theme.light_theme = Rc::new(config);
        }
    }
}

#[cfg(target_os = "macos")]
fn system_accent() -> Option<u32> {
    use objc2_app_kit::{NSColor, NSColorSpace};
    let color = NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(rgb(color.redComponent(), color.greenComponent(), color.blueComponent()))
}

#[cfg(target_os = "windows")]
fn system_accent() -> Option<u32> {
    // 0xAABBGGRR, the color Settings > Personalization > Colors shows.
    let abgr = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\DWM").ok()?.get_u32("AccentColor").ok()?;
    Some(((abgr & 0xff) << 16) | (abgr & 0xff00) | ((abgr >> 16) & 0xff))
}

/// Linux answers through the async settings portal, see `portal_accent`.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn system_accent() -> Option<u32> {
    None
}

#[cfg(target_os = "linux")]
async fn portal_accent() -> Option<u32> {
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

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};

    #[gpui_kit::test]
    fn installs_the_rokartur_ui_palette_with_the_accent_as_the_selection(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let cx = cx.add_empty_window();
        cx.update(|window, cx| {
            super::install_palette(0x00ff00, cx);
            for (mode, background) in [(ThemeMode::Light, 0xffffff), (ThemeMode::Dark, 0x101010)] {
                Theme::change(mode, Some(window), cx);
                assert_eq!(cx.theme().background, gpui_kit::rgb(background).into());
                assert_eq!(cx.theme().selection, gpui_kit::rgba(0x00ff005c).into());
                assert_eq!(cx.theme().radius_lg, gpui_kit::px(16.));
                assert_eq!((cx.theme().font_family.as_ref(), cx.theme().mono_font_family.as_ref()), ("Inter", "JetBrains Mono"));
            }
        });
    }
}
