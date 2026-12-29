//! How the interface looks: the colors, fonts and sizes every view reads, as the web interface's variables had them. A
//! view takes a color as `look(cx).text_muted`, `var(--text-muted)` in the web's CSS, and mixes it with `mix`,
//! `mix_srgb` and `fade`. The appearance settings write `Choice`; the kit's own controls take their theme from here.

pub mod color;
pub mod elements;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

pub use color::{fade, mix, mix_srgb};
use gpui_kit::component::input::CursorBlink;
use gpui_kit::component::{Theme, ThemeConfig, ThemeMode, ThemeSet};
use gpui_kit::{App, BoxShadow, Font, FontFallbacks, FontFeatures, FontWeight, Global, Hsla, Pixels, SharedString, Styled, Window, WindowAppearance, blurs_backdrops, point, px};

macro_rules! tokens {
    ($($field:ident: $variable:literal,)*) => {
        /// Every color variable of the interface.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Tokens {
            $(pub $field: Hsla,)*
        }

        impl Tokens {
            /// The variables by name, and the text of each.
            fn read(value: &dyn Fn(&str) -> Option<String>) -> Tokens {
                let read = |name: &str| color::hsla(color::parse(&format!("var({name})"), value).unwrap_or_default());
                Tokens { $($field: read($variable),)* }
            }
        }

        #[cfg(test)]
        const NAMES: &[&str] = &[$($variable,)*];
    };
}

tokens! {
    background: "--background",
    surface: "--surface",
    surface_raised: "--surface-raised",
    surface_muted: "--surface-muted",
    surface_pressed: "--surface-pressed",
    surface_thumb: "--surface-thumb",
    foreground: "--foreground",
    text_secondary: "--text-secondary",
    text_muted: "--text-muted",
    border: "--border",
    border_subtle: "--border-subtle",
    border_strong: "--border-strong",
    accent: "--accent",
    accent_strong: "--accent-strong",
    accent_subtle: "--accent-subtle",
    accent_foreground: "--accent-foreground",
    ring: "--ring",
    control_on: "--control-on",
    control_glyph: "--control-glyph",
    control_track: "--control-track",
    control_track_hover: "--control-track-hover",
    control_surface: "--control-surface",
    control_thumb: "--control-thumb",
    control_thumb_on: "--control-thumb-on",
    control_on_subtle: "--control-on-subtle",
    control_fill: "--control-fill",
    tone_teal: "--tone-teal",
    tone_sky: "--tone-sky",
    tone_orchid: "--tone-orchid",
    tone_violet: "--tone-violet",
    tone_rose: "--tone-rose",
    tone_amber: "--tone-amber",
    tone_green: "--tone-green",
    success: "--success",
    warning: "--warning",
    danger: "--danger",
    info: "--info",
    series_1: "--series-1",
    series_2: "--series-2",
    series_3: "--series-3",
    series_4: "--series-4",
    syntax_string: "--syntax-string",
    syntax_number: "--syntax-number",
    syntax_keyword: "--syntax-keyword",
    syntax_type: "--syntax-type",
    syntax_function: "--syntax-function",
    syntax_property: "--syntax-property",
    activity_ring_1: "--activity-ring-1",
    activity_ring_2: "--activity-ring-2",
    activity_ring_3: "--activity-ring-3",
    composer_outline: "--composer-outline",
    details_surface: "--details-surface",
    window_heading: "--window-heading",
    window_primary: "--window-primary",
    window_primary_foreground: "--window-primary-foreground",
    settings_primary: "--settings-primary",
    chip_ink: "--chip-ink",
    accent_ink: "--accent-ink",
    window_secondary: "--window-secondary",
    focus_outline: "--focus-outline",
    selection: "--selection",
    composer_stop: "--composer-stop",
}

const LIGHT: &str = include_str!("look/light.css");
const DARK: &str = include_str!("look/dark.css");

/// libadwaita's blue, for a Linux desktop whose portal names no accent.
const FALLBACK_ACCENT: &str = "#3584e4";

/// Inter 4.1 at the two weights the interface has, JetBrains Mono 2.304; each OFL with its license beside it. macOS
/// draws the interface in its own font.
const FONTS: [&[u8]; 3] =
    [include_bytes!("../assets/fonts/inter/Inter-Regular.ttf"), include_bytes!("../assets/fonts/inter/Inter-Medium.ttf"), include_bytes!("../assets/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf")];

/// What the appearance settings decide; the default is a new installation's.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// None follows the system.
    pub dark: Option<bool>,
    /// The accent as CSS says it; None is the system's.
    pub accent: Option<String>,
    /// Variables a theme or the contrast setting writes over the sheet's, per mode: `--name` and a CSS color.
    pub light: BTreeMap<String, String>,
    pub darks: BTreeMap<String, String>,
    /// The colors a theme gives code in the editor, by class: `keyword`, `string`, `comment`, `number`, `function`,
    /// `type`, `variable`, `constant` and `operator`.
    pub code_light: BTreeMap<String, String>,
    pub code_dark: BTreeMap<String, String>,
    pub sans: Vec<String>,
    pub mono: Vec<String>,
    pub composer: Vec<String>,
    pub terminal: Vec<String>,
    /// The size a rem is, 16 by default. The whole interface is drawn as much larger, so a rem of its pixels stays 16.
    pub interface_size: f32,
    /// This and the next two are real pixels, whatever the interface's size: `fixed` gives them to a view.
    pub prompt_size: f32,
    pub code_size: f32,
    pub terminal_size: f32,
    /// How much of a floating surface is paint, 0.4 to 1.
    pub glass: f32,
    pub panel_animation: Duration,
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub chat_width: ChatWidth,
    /// How wide an agent's HTML answer is.
    pub html_preview_width: ChatWidth,
    /// Every conversation has one width of the right panel.
    pub shared_panel_width: bool,
    /// The corners, in the order of `radius::VARIABLES`.
    pub radii: [f32; 8],
    /// What the theme's CSS gives single elements.
    pub elements: elements::Elements,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatWidth {
    #[default]
    Comfortable,
    Wide,
    Full,
}

impl Choice {
    /// A size in real pixels, in those of the interface.
    pub fn fixed(&self, size: f32) -> f32 {
        size * 16. / self.interface_size
    }
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            dark: None,
            accent: None,
            light: BTreeMap::new(),
            darks: BTreeMap::new(),
            code_light: BTreeMap::new(),
            code_dark: BTreeMap::new(),
            sans: Vec::new(),
            mono: Vec::new(),
            composer: Vec::new(),
            terminal: Vec::new(),
            interface_size: 16.,
            prompt_size: 14.,
            code_size: 13.,
            terminal_size: 12.,
            glass: 0.8,
            panel_animation: Duration::ZERO,
            reduced_motion: false,
            high_contrast: false,
            chat_width: ChatWidth::Comfortable,
            html_preview_width: ChatWidth::Comfortable,
            shared_panel_width: false,
            radii: radius::DEFAULT,
            elements: elements::Elements::new(),
        }
    }
}

#[derive(Clone)]
pub struct Look {
    pub tokens: Tokens,
    pub dark: bool,
    pub choice: Choice,
    /// The chosen accent, or the system's.
    pub system_accent: Hsla,
    /// The system asks for less motion, or the setting does.
    pub reduced_motion: bool,
    pub sans: Font,
    /// The text of what opens over the window: menus, dialogs, tooltips. The web gives those its own Inter.
    pub popup: Font,
    pub mono: Font,
    pub composer: Font,
    pub terminal: Font,
    /// The system's own.
    accent_text: String,
    /// The View menu's size of the whole interface, 1 is the actual one.
    pub zoom: f32,
}

impl Global for Look {}

impl Look {
    /// The chosen accent as CSS says it, or the system's.
    fn accent_text(&self) -> &str {
        self.choice.accent.as_deref().unwrap_or(&self.accent_text)
    }
}

impl std::ops::Deref for Look {
    type Target = Tokens;

    fn deref(&self) -> &Tokens {
        &self.tokens
    }
}

pub fn look(cx: &App) -> &Look {
    cx.global::<Look>()
}

/// The raised ground of what floats over the page: the page shows through it, blurred, by as much as the glass setting
/// leaves. It is solid where the engine cannot blur.
pub fn glass<E: Styled>(element: E, cx: &App) -> E {
    let look = look(cx);
    if look.choice.glass >= 1. || !blurs_backdrops() {
        return element.bg(look.surface_raised);
    }
    let (blur, saturate) = if look.dark { (16., 1.08) } else { (12., 1.14) };
    element.bg(fade(look.surface_raised, look.choice.glass)).backdrop_blur(px(blur), saturate)
}

/// Loads the fonts, reads the system and paints `choice`; call it in each new window, whose appearance it follows.
pub fn install(choice: Choice, window: &mut Window, cx: &mut App) {
    if !cx.has_global::<Look>() {
        cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).to_vec()).expect("the bundled fonts load");
        // A caret that blinks forever draws the composer twice a second, which alone breaks the idle CPU budget.
        Theme::update(cx, |theme| theme.cursor_blink = CursorBlink::blinking(Duration::from_millis(500)).with_idle_timeout(Duration::from_secs(10)));
        paint(choice, is_dark(window.appearance()), FALLBACK_ACCENT.into(), cx);
        // The driver's `appearance` switches the kit's theme alone.
        #[cfg(feature = "driver")]
        cx.observe_global::<Theme>(|cx| {
            let (dark, look) = (Theme::global(cx).is_dark(), look(cx));
            if dark != look.dark {
                paint(look.choice.clone(), dark, look.accent_text.clone(), cx);
                // What else follows the system goes with it.
                let mut system = cx.try_global::<Emulated>().copied().unwrap_or_default();
                system.dark = Some(dark);
                cx.set_global(system);
                if cx.has_global::<crate::ui::appearance::Appearance>() {
                    crate::ui::appearance::refresh(cx);
                }
            }
        })
        .detach();
    }
    window.set_interface_scale(scale(cx), cx);
    read_accent(cx);
    window
        .observe_window_appearance(|window, cx| {
            let look = look(cx);
            let (choice, accent) = (look.choice.clone(), look.accent_text.clone());
            paint(choice, is_dark(window.appearance()), accent, cx);
            // macOS has an accent per appearance.
            read_accent(cx);
        })
        .detach();
}

fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

/// Asks the system for its accent, off the main thread, and paints with it.
fn read_accent(cx: &mut App) {
    // D-Bus answers on a thread of its own, and gpui's test scheduler aborts the program for that.
    if cfg!(all(test, target_os = "linux")) {
        return;
    }
    cx.spawn(async move |cx| {
        let Some(accent) = ade_host::system_accent().await else { return };
        cx.update(|cx| {
            let look = look(cx);
            if look.accent_text != accent {
                paint(look.choice.clone(), system_dark(cx), accent, cx);
            }
        });
    })
    .detach();
}

pub fn system_dark(cx: &App) -> bool {
    #[cfg(feature = "driver")]
    if let Some(dark) = cx.try_global::<Emulated>().and_then(|system| system.dark) {
        return dark;
    }
    is_dark(cx.window_appearance())
}

/// What an end to end test says the system asks for, in place of what it does.
#[cfg(feature = "driver")]
#[derive(Clone, Copy, Default)]
pub struct Emulated {
    pub dark: Option<bool>,
    pub more_contrast: Option<bool>,
}

#[cfg(feature = "driver")]
impl Global for Emulated {}

/// Every variable of the sheet as the windows are painted with it.
#[cfg(feature = "driver")]
pub fn painted(cx: &App) -> BTreeMap<String, String> {
    let look = look(cx);
    let (sheet, over) = if look.dark { (DARK, &look.choice.darks) } else { (LIGHT, &look.choice.light) };
    let names = sheet.lines().filter_map(|line| Some(line.split_once(": ")?.0)).chain(over.keys().map(String::as_str)).chain(["--system-accent"]);
    names.filter_map(|name| Some((name.to_string(), variable(look.dark, over, look.accent_text(), name)?))).collect()
}

/// Whether a window has been painted: the settings are read before the first.
pub fn is_installed(cx: &App) -> bool {
    cx.has_global::<Look>()
}

/// The accent the windows are painted with, as CSS says it.
pub fn accent_text(cx: &App) -> String {
    cx.try_global::<Look>().map_or_else(|| FALLBACK_ACCENT.into(), |look| look.accent_text().into())
}

/// The system's accent as CSS says it, whatever the user chose.
pub fn system_accent_text(cx: &App) -> String {
    cx.try_global::<Look>().map_or_else(|| FALLBACK_ACCENT.into(), |look| look.accent_text.clone())
}

/// The text of a variable as the sheet of a mode has it, with `over` in place of its own.
pub fn variable(dark: bool, over: &BTreeMap<String, String>, accent: &str, name: &str) -> Option<String> {
    variables(if dark { DARK } else { LIGHT }, over, accent)(name)
}

/// Paints every window with `choice`.
pub fn choose(choice: Choice, cx: &mut App) {
    let accent = look(cx).accent_text.clone();
    paint(choice, system_dark(cx), accent, cx);
    resize(cx);
}

/// Shows the whole interface at `scale`, 1 is the actual size.
pub fn zoom(scale: f32, cx: &mut App) {
    cx.global_mut::<Look>().zoom = scale;
    resize(cx);
}

/// How much larger than its own pixels the interface is drawn: by the size the settings give it and the View menu's.
pub fn scale(cx: &App) -> f32 {
    let look = look(cx);
    look.choice.interface_size / 16. * look.zoom
}

/// How much larger the settings alone make the interface: the page's `rem` against its usual 16 px.
pub fn grown(cx: &App) -> f32 {
    look(cx).choice.interface_size / 16.
}

/// The width of the window as the page counted it, for its media queries and the widths it kept in `px`: a larger
/// interface has larger parts in a page as wide as before, while the View menu's zoom made the page narrower. By the
/// scale the window has now, which follows a changed setting a moment later.
pub fn page_width(window: &Window, cx: &App) -> f32 {
    f32::from(window.viewport_size().width) * window.interface_scale() / look(cx).zoom
}

/// The window's height as [`page_width`] counts.
pub fn page_height(window: &Window, cx: &App) -> f32 {
    f32::from(window.viewport_size().height) * window.interface_scale() / look(cx).zoom
}

/// The page's own `px`, for what it measured in them: like [`page_px`], where no app is at hand. `use look::page::{icon, px,
/// text}` in place of the usual ones keeps a whole file at its size under a larger interface.
pub mod page {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use gpui_kit::{Pixels, Styled};

    static GROWN: AtomicU32 = AtomicU32::new(0);

    pub(super) fn grow(by: f32) {
        GROWN.store(by.to_bits(), Relaxed);
    }

    pub fn length(length: f32) -> f32 {
        match f32::from_bits(GROWN.load(Relaxed)) {
            0. => length,
            grown => length / grown,
        }
    }

    pub fn px(size: f32) -> Pixels {
        gpui_kit::px(length(size))
    }

    pub fn text<E: Styled>(element: E, weight: u16, size: f32, line: f32) -> E {
        super::text(element, weight, length(size), length(line))
    }
}

/// A length in the page's `px`, which a larger interface left alone, in the interface's own pixels.
pub fn page_px(length: f32, cx: &App) -> Pixels {
    px(length / grown(cx))
}

/// The window the change was asked in is being updated now, and would be left out.
fn resize(cx: &mut App) {
    cx.defer(|cx| {
        let scale = scale(cx);
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, cx| window.set_interface_scale(scale, cx));
        }
    });
}

/// `sheet`'s variables with `over` in place of theirs.
fn variables<'a>(sheet: &'a str, over: &'a BTreeMap<String, String>, accent: &'a str) -> impl Fn(&str) -> Option<String> + 'a {
    let sheet: BTreeMap<&str, &str> = sheet.lines().filter_map(|line| line.trim_end_matches(';').split_once(": ")).collect();
    move |name| {
        let text = over.get(name).map(String::as_str).or_else(|| sheet.get(name).copied());
        if name == "--system-accent" { Some(accent.into()) } else { text.map(|text| text.replace("ACCENT", accent)) }
    }
}

fn paint(choice: Choice, system_dark: bool, accent: String, cx: &mut App) {
    page::grow(choice.interface_size / 16.);
    let dark = choice.dark.unwrap_or(system_dark);
    radius::set(choice.radii);
    let (sheet, over) = if dark { (DARK, &choice.darks) } else { (LIGHT, &choice.light) };
    let shown = choice.accent.as_deref().unwrap_or(&accent);
    let mut tokens = Tokens::read(&variables(sheet, over, shown));
    if choice.high_contrast {
        tokens.focus_outline = tokens.foreground;
    }
    let look = Look {
        dark,
        system_accent: color::hsla(color::parse(shown, &|_| None).unwrap_or_default()),
        reduced_motion: choice.reduced_motion || cx.reduce_motion(),
        sans: font(&choice.sans, SANS),
        popup: font(&choice.sans, &["Inter", "Segoe UI"]),
        mono: font(&choice.mono, MONO),
        composer: font(if choice.composer.is_empty() { &choice.sans } else { &choice.composer }, SANS),
        terminal: font(if choice.terminal.is_empty() { &choice.mono } else { &choice.terminal }, MONO),
        tokens,
        choice,
        accent_text: accent,
        zoom: cx.try_global::<Look>().map_or(1., |look| look.zoom),
    };
    dress_kit(&look, cx);
    cx.set_global(look);
    cx.refresh_windows();
}

/// `-apple-system` on macOS, then what the web's stack names.
const SANS: &[&str] = if cfg!(target_os = "macos") {
    &[".SystemUIFont", "Inter"]
} else if cfg!(windows) {
    &["Inter", "Segoe UI"]
} else {
    &["Inter", "sans-serif"]
};
const MONO: &[&str] = if cfg!(target_os = "macos") {
    &["JetBrains Mono", "Menlo"]
} else if cfg!(windows) {
    &["JetBrains Mono", "Consolas"]
} else {
    &["JetBrains Mono", "monospace"]
};

/// The first family of `chosen` and `fallback`, with the others behind it for what it has no glyph for.
fn font(chosen: &[String], fallback: &[&str]) -> Font {
    let mut families: Vec<String> = chosen.iter().cloned().chain(fallback.iter().map(|family| family.to_string())).collect();
    let family = families.remove(0);
    Font { family: family.into(), features: FontFeatures::default(), fallbacks: Some(FontFallbacks::from_fonts(families)), weight: FontWeight::NORMAL, style: Default::default() }
}

/// The colors of code in the editor, as the kit's theme says them: those of the theme in use, else the app's own
/// (`editor-appearance.ts`).
fn code_colors(look: &Look) -> serde_json::Value {
    let own = if look.dark { &look.choice.code_dark } else { &look.choice.code_light };
    let of = |class: &str, light: &str, dark: &str| -> String {
        let text = own.get(class).map(|text| text.replace("ACCENT", look.accent_text()));
        let color = text.and_then(|text| color::parse(&text, &|_| None)).or_else(|| color::parse(if look.dark { dark } else { light }, &|_| None));
        color::hex(color.unwrap_or_default())
    };
    let (plain, quiet) = (color::hex(color::of(look.tokens.foreground)), color::hex(color::of(look.tokens.text_secondary)));
    let (keyword, string) = (of("keyword", "#cf1740", "#ff6d8b"), of("string", "#0a3069", "#a5d6ff"));
    let (constant, kind) = (of("constant", "#0550ae", "#79c0ff"), of("type", "#953800", "#ffa657"));
    let variable = of("variable", &plain, &plain);
    let syntax = [
        ("keyword", &keyword),
        ("preproc", &keyword),
        ("variable.special", &keyword),
        ("string", &string),
        // The web's editor leaves both in the text's own color.
        ("string.escape", &plain),
        ("string.regex", &plain),
        ("number", &of("number", "#0550ae", "#79c0ff")),
        ("function", &of("function", "#6639ba", "#d2a8ff")),
        ("type", &kind),
        ("tag", &kind),
        ("variable", &variable),
        // Where a variable or a function is made (`crate::highlight`).
        ("variant", &of("variable", "#a94406", "#ffa657")),
        ("property", &variable),
        ("attribute", &variable),
        ("label", &variable),
        ("constant", &constant),
        ("boolean", &constant),
        ("operator", &of("operator", "#006e8c", "#56d4fc")),
        ("punctuation", &plain),
    ];
    let mut syntax: serde_json::Map<String, serde_json::Value> = syntax.into_iter().map(|(name, color)| (name.into(), serde_json::json!({ "color": color }))).collect();
    syntax.insert("comment".into(), serde_json::json!({ "color": of("comment", &quiet, &quiet), "font_style": "italic" }));
    let hex = |color: Hsla| color::hex(color::of(color));
    serde_json::json!({
        "editor.background": hex(look.tokens.background),
        "editor.foreground": plain,
        "editor.active_line.background": hex(look.tokens.surface_muted),
        "editor.line_number": quiet,
        "editor.active_line_number": quiet,
        "error": hex(look.tokens.danger),
        "warning": hex(look.tokens.warning),
        "info": hex(look.tokens.info),
        "syntax": syntax,
    })
}

/// The kit's own controls in the same colors: a theme of its own form for each mode, made from the tokens.
fn dress_kit(look: &Look, cx: &mut App) {
    let json = include_str!("../assets/theme.json");
    let variables = |name: &str| -> Hsla {
        let tokens = &look.tokens;
        match name {
            "background" | "tab.active.background" => tokens.background,
            "popover.background" | "list.background" | "list.even.background" => tokens.surface_raised,
            "secondary.background" | "button.background" | "button.secondary.background" | "button.danger.background" => tokens.surface,
            "sidebar.background" | "title_bar.background" => tokens.surface,
            "border" | "list.active.border" | "sidebar.border" | "title_bar.border" | "window.border" => tokens.border,
            "input.border" | "scrollbar.thumb.background" => tokens.border_strong,
            "ring" => tokens.focus_outline,
            "selection.background" => tokens.selection,
            "muted.background" | "accent.background" | "list.hover.background" | "list.active.background" | "list.head.background" | "secondary.hover.background" => tokens.surface_muted,
            "button.hover.background" | "button.secondary.hover.background" | "button.danger.hover.background" | "sidebar.accent.background" | "skeleton.background" => tokens.surface_muted,
            "tab_bar.segmented.background" => tokens.surface_muted,
            "muted.foreground" | "tab.foreground" | "scrollbar.thumb.hover.background" => tokens.text_muted,
            "secondary.foreground" | "link.hover" => tokens.text_secondary,
            "primary.background" | "button.primary.background" | "sidebar.primary.background" | "slider.background" | "progress.bar.background" => tokens.accent,
            "primary.hover.background" | "button.primary.hover.background" | "primary.active.background" | "button.primary.active.background" => tokens.accent_strong,
            "primary.foreground" | "button.primary.foreground" | "sidebar.primary.foreground" => tokens.accent_foreground,
            "secondary.active.background" | "button.active.background" | "button.secondary.active.background" | "button.danger.active.background" => tokens.surface_pressed,
            "danger.background" | "button.danger.foreground" => tokens.danger,
            "warning.background" => tokens.warning,
            "success.background" => tokens.success,
            "info.background" => tokens.info,
            "danger.foreground" | "warning.foreground" | "success.foreground" | "info.foreground" => tokens.background,
            "switch.background" => tokens.control_track,
            "switch.thumb.background" | "slider.thumb.background" => tokens.control_thumb,
            "scrollbar.background" | "tab_bar.background" | "tab.background" => gpui_kit::transparent_black(),
            "overlay" => fade(gpui_kit::black(), 0.32),
            _ => tokens.foreground,
        }
    };
    let mut set: serde_json::Value = serde_json::from_str(json).expect("assets/theme.json parses");
    for theme in set["themes"].as_array_mut().into_iter().flatten() {
        theme["font.family"] = look.sans.family.to_string().into();
        theme["mono_font.family"] = look.mono.family.to_string().into();
        theme["highlight"] = code_colors(look);
        for (name, value) in theme["colors"].as_object_mut().into_iter().flatten() {
            *value = color::hex(color::of(variables(name))).into();
        }
    }
    let set: ThemeSet = serde_json::from_value(set).expect("the kit's theme parses");
    let theme = Theme::global_mut(cx);
    for config in set.themes {
        let config: Rc<ThemeConfig> = Rc::new(config);
        if config.mode.is_dark() { theme.dark_theme = config } else { theme.light_theme = config }
    }
    Theme::change(if look.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
}

/// One layer of a CSS `box-shadow`: black at `alpha`.
pub fn shadow(alpha: f32, y: f32, blur: f32, spread: f32) -> BoxShadow {
    // `blur` is the CSS one; GPUI's shader takes the gaussian's deviation, half of it.
    BoxShadow { color: gpui_kit::hsla(0., 0., 0., alpha), offset: point(px(0.), px(y)), blur_radius: px(blur / 2.), spread_radius: px(spread), inset: false }
}

/// `--shadow-resting`: a surface at rest.
pub fn resting() -> Vec<BoxShadow> {
    vec![shadow(0.1, 1., 3., 0.), shadow(0.1, 1., 2., -1.)]
}

/// `--shadow-raised`: menus and popovers.
pub fn raised() -> Vec<BoxShadow> {
    vec![shadow(0.1, 10., 15., -3.), shadow(0.1, 4., 6., -4.)]
}

/// `--shadow-floating`: dialogs and sheets.
pub fn floating() -> Vec<BoxShadow> {
    vec![shadow(0.1, 20., 25., -5.), shadow(0.1, 8., 10., -6.)]
}

/// The radii of @rokartur/ui 6.2.0 and Tailwind, at a rem of 16 px. A theme's CSS can set them, so each is asked for
/// as it is drawn.
pub mod radius {
    use std::cell::Cell;
    use std::ops::Mul;

    use gpui_kit::{AbsoluteLength, Pixels, px};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Radius(usize);

    pub const SM: Radius = Radius(0);
    pub const MD: Radius = Radius(1);
    pub const LG: Radius = Radius(2);
    pub const XL: Radius = Radius(3);
    pub const XL2: Radius = Radius(4);
    pub const CONTROL: Radius = Radius(5);
    pub const PANEL: Radius = Radius(6);
    pub const SURFACE: Radius = Radius(7);

    /// The variable of each, and how many times `--radius` it is where it follows that one.
    pub const VARIABLES: [(&str, Option<f32>); 8] = [
        ("--radius-sm", None),
        ("--radius-md", None),
        ("--radius-lg", None),
        ("--radius-xl", None),
        ("--radius-2xl", None),
        ("--radius-control", Some(1.8)),
        ("--radius-panel", Some(2.2)),
        ("--radius-surface", Some(2.6)),
    ];
    pub const DEFAULT: [f32; 8] = [4., 6., 8., 12., 16., 12.96, 15.84, 18.72];

    thread_local! {
        /// Those of the look in use. Views are drawn on one thread.
        static NOW: Cell<[f32; 8]> = const { Cell::new(DEFAULT) };
    }

    pub(super) fn set(radii: [f32; 8]) {
        NOW.set(radii);
    }

    impl From<Radius> for Pixels {
        fn from(radius: Radius) -> Pixels {
            px(NOW.get()[radius.0])
        }
    }

    impl From<Radius> for AbsoluteLength {
        fn from(radius: Radius) -> AbsoluteLength {
            Pixels::from(radius).into()
        }
    }

    impl Mul<f32> for Radius {
        type Output = Pixels;

        fn mul(self, times: f32) -> Pixels {
            Pixels::from(self) * times
        }
    }
}

/// The durations of @rokartur/ui.
pub mod duration {
    use std::time::Duration;

    pub const INSTANT: Duration = Duration::from_millis(75);
    pub const EXIT: Duration = Duration::from_millis(105);
    pub const FAST: Duration = Duration::from_millis(110);
    pub const STANDARD: Duration = Duration::from_millis(145);
    pub const LAYOUT: Duration = Duration::from_millis(200);
    pub const CONSIDERED: Duration = Duration::from_millis(240);
}

/// A CSS `font` shorthand: weight, size and line height in px.
pub fn text<E: gpui_kit::Styled>(element: E, weight: u16, size: f32, line: f32) -> E {
    element.font_weight(FontWeight(f32::from(weight))).text_size(px(size)).line_height(px(line))
}

/// The family of code, for an element.
pub fn mono_family(cx: &App) -> SharedString {
    look(cx).mono.family.clone()
}

/// The height of a pane's title bar, `--title-height`.
pub fn title_height() -> Pixels {
    page::px(52.)
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use gpui_kit::component::ActiveTheme as _;

    use super::*;

    #[test]
    fn both_sheets_name_every_token_and_only_colors() {
        for sheet in [LIGHT, DARK] {
            let none = BTreeMap::new();
            let value = variables(sheet, &none, "#0a84ff");
            for name in NAMES {
                assert!(color::parse(&format!("var({name})"), &value).is_some(), "{name}");
            }
        }
    }

    #[gpui_kit::test]
    fn a_themes_colors_replace_the_sheets_and_reach_the_kit(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let darks = BTreeMap::from([("--background".to_string(), "#002b36".to_string()), ("--accent".into(), "ACCENT".into())]);
            paint(Choice { dark: Some(true), darks, ..Choice::default() }, false, "#0a84ff".into(), cx);
            assert_eq!(color::hex(color::of(look(cx).background)), "#002b36ff");
            assert_eq!(color::hex(color::of(look(cx).system_accent)), "#0a84ffff");
            assert_eq!(color::hex(color::of(look(cx).tokens.accent)), "#0a84ffff");
            assert_eq!(cx.theme().background, look(cx).background);
            assert!(cx.theme().is_dark());
            let code = |name: &str, cx: &App| color::hex(color::of(cx.theme().highlight_theme.style(name).unwrap().color.unwrap()));
            assert_eq!(
                [code("keyword", cx), code("variable", cx), code("comment.doc", cx)],
                ["#ff6d8bff".to_string(), color::hex(color::of(look(cx).foreground)), color::hex(color::of(look(cx).text_secondary))]
            );
            let code_dark = BTreeMap::from([("keyword".to_string(), "ACCENT".to_string()), ("string".into(), "no color".into())]);
            paint(Choice { dark: Some(true), code_dark, ..Choice::default() }, false, "#0a84ff".into(), cx);
            assert_eq!([code("keyword", cx), code("string", cx)], ["#0a84ffff", "#a5d6ffff"]);
            paint(Choice::default(), false, "#0a84ff".into(), cx);
            assert_eq!(color::hex(color::of(look(cx).background)), "#fcfcfcff");
        });
    }
}
