use std::borrow::Cow;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::CursorBlink;
use gpui_kit::component::{Theme, ThemeConfig, ThemeMode, ThemeSet};
use gpui_kit::{App, Global, Window};

use crate::store::Appearance;

/// The appearance and the imported theme the settings pick, as JSON with `ACCENT` in it.
#[derive(Clone, Default)]
pub struct Chosen {
    pub appearance: Appearance,
    pub theme: Option<String>,
}

impl Global for Chosen {}

/// libadwaita's default blue, for a Linux desktop whose portal reports no accent.
const FALLBACK_ACCENT: u32 = 0x3584e4;

/// The families `assets/theme.json` names and `ui::DISPLAY_FONT`, each OFL with its license beside it: Inter 4.1 and Geist 1.10
/// at @rokartur/ui's two weights, JetBrains Mono 2.304.
const FONTS: [&[u8]; 5] = [
    include_bytes!("../../assets/fonts/inter/Inter-Regular.ttf"),
    include_bytes!("../../assets/fonts/inter/Inter-Medium.ttf"),
    include_bytes!("../../assets/fonts/geist/Geist-Regular.ttf"),
    include_bytes!("../../assets/fonts/geist/Geist-Medium.ttf"),
    include_bytes!("../../assets/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf"),
];

/// Installs the @rokartur/ui fonts and palette (`assets/theme.json`, its `styles.css` tokens in sRGB) with the system accent as
/// the text selection color, then the imported theme and appearance `chosen` picks; the system's appearance applies
/// unless one is picked.
pub fn install(chosen: Chosen, window: &mut Window, cx: &mut App) {
    cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).to_vec()).expect("the bundled fonts load");
    cx.set_global(chosen);
    install_palette(ade_core::accent::system().unwrap_or(FALLBACK_ACCENT), cx);
    // A caret that blinks forever redraws the composer twice a second, which alone breaks the idle CPU budget.
    Theme::update(cx, |theme| theme.cursor_blink = CursorBlink::blinking(Duration::from_millis(500)).with_idle_timeout(Duration::from_secs(10)));
    apply_mode(window, cx);
    // macOS resolves its accent per appearance, so it is read again on each switch.
    window
        .observe_window_appearance(|window, cx| {
            if let Some(accent) = ade_core::accent::system() {
                install_palette(accent, cx);
            }
            apply_mode(window, cx);
        })
        .detach();
    #[cfg(target_os = "linux")]
    {
        let handle = window.window_handle();
        cx.spawn(async move |cx| {
            let Some(accent) = ade_core::accent::portal().await else { return };
            let _ = handle.update(cx, |_, window, cx| {
                install_palette(accent, cx);
                apply_mode(window, cx);
            });
        })
        .detach();
    }
}

/// What `settings` pick; a theme file that cannot be read leaves ADE's own, said in the log.
pub fn chosen(root: &std::path::Path, settings: &crate::store::Settings) -> Chosen {
    let theme = (!settings.theme.is_empty()).then(|| crate::ui::themes::read(root, &settings.theme)).and_then(|read| read.map_err(|error| eprintln!("ade: {error}")).ok());
    Chosen { appearance: settings.appearance, theme }
}

/// Switches to `chosen` after the settings changed.
pub fn choose(chosen: Chosen, window: &mut Window, cx: &mut App) {
    cx.set_global(chosen);
    install_palette(ade_core::accent::system().unwrap_or(FALLBACK_ACCENT), cx);
    apply_mode(window, cx);
}

/// The imported theme's mode, else the picked appearance, else the system's.
fn apply_mode(window: &mut Window, cx: &mut App) {
    let chosen = cx.global::<Chosen>().clone();
    let imported = chosen.theme.map(|json| if serde_json::from_str::<serde_json::Value>(&json).is_ok_and(|theme| theme["mode"] == "dark") { ThemeMode::Dark } else { ThemeMode::Light });
    match (imported, chosen.appearance) {
        (Some(mode), _) => Theme::change(mode, Some(window), cx),
        (None, Appearance::Light) => Theme::change(ThemeMode::Light, Some(window), cx),
        (None, Appearance::Dark) => Theme::change(ThemeMode::Dark, Some(window), cx),
        (None, Appearance::System) => Theme::sync_system_appearance(Some(window), cx),
    }
}

/// `accent` is `0xRRGGBB`; it replaces every `ACCENT` in the palette, alpha suffixes included. The imported theme takes
/// the place of ADE's own of its mode.
fn install_palette(accent: u32, cx: &mut App) {
    let accent = format!("#{accent:06x}");
    let json = include_str!("../../assets/theme.json").replace("ACCENT", &accent);
    let set: ThemeSet = serde_json::from_str(&json).expect("assets/theme.json parses");
    let imported = cx.try_global::<Chosen>().and_then(|chosen| chosen.theme.clone()).and_then(|json| serde_json::from_str::<ThemeConfig>(&json.replace("ACCENT", &accent)).ok());
    let theme = Theme::global_mut(cx);
    for config in set.themes {
        if config.mode.is_dark() {
            theme.dark_theme = Rc::new(config);
        } else {
            theme.light_theme = Rc::new(config);
        }
    }
    if let Some(config) = imported {
        if config.mode.is_dark() {
            theme.dark_theme = Rc::new(config);
        } else {
            theme.light_theme = Rc::new(config);
        }
    }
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
                assert_eq!(cx.theme().radius_lg, gpui_kit::px(12.));
                assert_eq!((cx.theme().font_family.as_ref(), cx.theme().mono_font_family.as_ref()), ("Inter", "JetBrains Mono"));
            }
        });
    }

    #[gpui_kit::test]
    fn a_picked_dark_theme_shows_even_when_light_is_picked(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let cx = cx.add_empty_window();
        let root = std::env::temp_dir().join(format!("ade-m15-theme-pick-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("Night.json");
        std::fs::write(&file, r##"{"type": "dark", "colors": {"editor.background": "#002b36", "editor.foreground": "#93a1a1"}}"##).unwrap();
        let name = crate::ui::themes::import(&file, &root).unwrap();
        cx.update(|window, cx| {
            let settings = crate::store::Settings { theme: name, appearance: crate::store::Appearance::Light, ..Default::default() };
            super::choose(super::chosen(&root, &settings), window, cx);
            assert_eq!(cx.theme().background, gpui_kit::rgb(0x002b36).into());
            let settings = crate::store::Settings { appearance: crate::store::Appearance::Light, ..Default::default() };
            super::choose(super::chosen(&root, &settings), window, cx);
            assert_eq!(cx.theme().background, gpui_kit::rgb(0xffffff).into());
        });
    }
}
