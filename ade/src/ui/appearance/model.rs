//! The appearance settings as plain data: what they may hold, how they are stored, and what they become
//! (`appearance-model.ts`). The key and its JSON are those of the web interface, so a save goes both ways.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value, json};

use super::icons::{Icon, Tone};
use super::scenes::Scene;
use super::themes::{DEFAULT_THEME, LIMIT_THEMES, Mode, Theme, clean_stored_theme, is_id};

pub const STORAGE_KEY: &str = "agent.appearance.v1";
pub const STORAGE_VERSION: f64 = 1.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatWidth {
    #[default]
    Comfortable,
    Wide,
    Full,
}

/// How wide a page an agent wrote is shown in a conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewWidth {
    #[default]
    Chat,
    Wide,
    Full,
}

/// How a thread shows the machine it runs on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Identification {
    #[default]
    Artwork,
    Pill,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Forced {
    #[default]
    System,
    On,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub scheme: Scheme,
    /// None leaves it to the theme and the system.
    #[serde(serialize_with = "accent_name")]
    pub accent: Option<Tone>,
    /// Theme ids for the light and the dark scheme; each must have a palette for its mode.
    pub light_theme: String,
    pub dark_theme: String,
    /// 50 to 200; 100 leaves the theme's colors as they are.
    pub contrast: u16,
    /// 40 to 100: how much of a menu or panel surface is paint rather than see-through.
    pub glass: u16,
    /// The picture behind an empty session, or none.
    #[serde(serialize_with = "backdrop_name")]
    pub backdrop: Option<Scene>,
    pub app_icon: Icon,
    pub chat_width: ChatWidth,
    pub html_preview_width: PreviewWidth,
    pub shared_panel_width: bool,
    /// Whether the branch and worktree controls stay under the composer once a thread has started.
    pub persist_composer_context_strip: bool,
    /// 0 to 400 ms; 0 is no animation. Not saved as `panelAnimationMs`: 0.1.165 and older wrote a 0 there that nobody chose.
    pub panel_motion_ms: u16,
    pub environment_identification: Identification,
    pub reduced_motion: Forced,
    pub high_contrast: Forced,
    /// Whether a theme's own CSS applies.
    pub allow_custom_css: bool,
    pub font_size_interface: u16,
    pub font_size_prompt: u16,
    pub font_size_code: u16,
    pub font_size_terminal: u16,
    pub font_family_sans: String,
    pub font_family_composer: String,
    pub font_family_code: String,
    pub font_family_terminal: String,
    /// Whether the composer and the terminal have fonts of their own, or take the interface's and the code's.
    pub separate_fonts: bool,
    pub font_smoothing: bool,
}

fn accent_name<S: Serializer>(accent: &Option<Tone>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(accent.map_or("auto", Tone::name))
}

fn backdrop_name<S: Serializer>(backdrop: &Option<Scene>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(backdrop.map_or("none", Scene::id))
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            scheme: Scheme::System,
            accent: None,
            light_theme: DEFAULT_THEME.into(),
            dark_theme: DEFAULT_THEME.into(),
            contrast: 100,
            glass: 80,
            backdrop: Some(Scene::Horizon),
            app_icon: Icon::OWN,
            chat_width: ChatWidth::Comfortable,
            html_preview_width: PreviewWidth::Chat,
            shared_panel_width: false,
            persist_composer_context_strip: true,
            panel_motion_ms: 200,
            environment_identification: Identification::Artwork,
            reduced_motion: Forced::System,
            high_contrast: Forced::System,
            allow_custom_css: false,
            font_size_interface: 16,
            font_size_prompt: 14,
            font_size_code: 13,
            font_size_terminal: 12,
            font_family_sans: String::new(),
            font_family_composer: String::new(),
            font_family_code: String::new(),
            font_family_terminal: String::new(),
            separate_fonts: false,
            font_smoothing: true,
        }
    }
}

/// The least and the most of a number.
pub type Limits = (u16, u16);
pub const CONTRAST: Limits = (50, 200);
pub const GLASS: Limits = (40, 100);
pub const PANEL_ANIMATION: Limits = (0, 400);
pub const SIZE_INTERFACE: Limits = (12, 20);
pub const SIZE_PROMPT: Limits = (12, 20);
pub const SIZE_CODE: Limits = (10, 18);
pub const SIZE_TERMINAL: Limits = (8, 20);

// ---- font families ----

const GENERIC: [&str; 12] = ["serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui", "ui-serif", "ui-sans-serif", "ui-monospace", "ui-rounded", "emoji", "math"];
const KEYWORDS: [&str; 6] = ["inherit", "initial", "unset", "revert", "revert-layer", "default"];

pub fn is_generic(name: &str) -> bool {
    GENERIC.contains(&name.to_ascii_lowercase().as_str())
}

fn is_family(name: &str) -> bool {
    let mut letters = name.chars();
    letters.next().is_some_and(char::is_alphanumeric) && name.chars().count() <= 64 && letters.all(|letter| letter.is_alphanumeric() || " _.+-".contains(letter))
}

/// The font families in what the user typed: only plain names survive.
pub fn families(input: &str) -> Vec<String> {
    let mut names = Vec::new();
    for raw in input.chars().take(600).collect::<String>().split(',') {
        let mut name = raw.trim();
        for quote in ['"', '\''] {
            if let Some(inner) = name.strip_prefix(quote).and_then(|name| name.strip_suffix(quote)) {
                name = inner.trim();
                break;
            }
        }
        if is_family(name) && !KEYWORDS.iter().any(|keyword| keyword.eq_ignore_ascii_case(name)) {
            names.push(name.to_string());
        }
        if names.len() == 8 {
            break;
        }
    }
    names
}

/// The same list as it is stored and shown: quoted where CSS needs it.
pub fn clean_families(input: &str) -> String {
    let quoted = |name: String| if GENERIC.contains(&name.as_str()) || name.chars().all(|letter| letter.is_ascii_alphabetic() || letter == '-') { name } else { format!("\"{name}\"") };
    families(input).into_iter().map(quoted).collect::<Vec<_>>().join(", ")
}

// ---- reading and writing ----

/// Settings from untrusted data: every field is valid or its default.
pub fn normalize(raw: &Value) -> Settings {
    fn read<T: DeserializeOwned>(raw: &Value, key: &str, default: T) -> T {
        raw.get(key).and_then(|value| T::deserialize(value).ok()).unwrap_or(default)
    }
    let number = |key: &str, (least, most): Limits, default: u16| match raw.get(key).and_then(Value::as_f64) {
        Some(value) => (value + 0.5).floor().clamp(f64::from(least), f64::from(most)) as u16,
        None => default,
    };
    let theme = |key: &str| raw.get(key).and_then(Value::as_str).filter(|id| is_id(id, 64)).unwrap_or(DEFAULT_THEME).to_string();
    let family = |key: &str| clean_families(raw.get(key).and_then(Value::as_str).unwrap_or_default());
    let d = Settings::default();
    Settings {
        scheme: read(raw, "scheme", d.scheme),
        accent: raw.get("accent").and_then(Value::as_str).and_then(Tone::named).filter(|tone| Tone::accents().contains(tone)),
        light_theme: theme("lightTheme"),
        dark_theme: theme("darkTheme"),
        contrast: number("contrast", CONTRAST, d.contrast),
        glass: number("glass", GLASS, d.glass),
        backdrop: match raw.get("backdrop").and_then(Value::as_str) {
            Some("none") => None,
            name => name.and_then(Scene::from_id).or(d.backdrop),
        },
        app_icon: raw.get("appIcon").and_then(Value::as_str).and_then(|name| name.parse().ok()).unwrap_or(d.app_icon),
        chat_width: read(raw, "chatWidth", d.chat_width),
        html_preview_width: read(raw, "htmlPreviewWidth", d.html_preview_width),
        shared_panel_width: read(raw, "sharedPanelWidth", d.shared_panel_width),
        persist_composer_context_strip: read(raw, "persistComposerContextStrip", d.persist_composer_context_strip),
        panel_motion_ms: number("panelMotionMs", PANEL_ANIMATION, d.panel_motion_ms),
        environment_identification: read(raw, "environmentIdentification", d.environment_identification),
        reduced_motion: read(raw, "reducedMotion", d.reduced_motion),
        high_contrast: read(raw, "highContrast", d.high_contrast),
        allow_custom_css: read(raw, "allowCustomCss", d.allow_custom_css),
        font_size_interface: number("fontSizeInterface", SIZE_INTERFACE, d.font_size_interface),
        font_size_prompt: number("fontSizePrompt", SIZE_PROMPT, d.font_size_prompt),
        font_size_code: number("fontSizeCode", SIZE_CODE, d.font_size_code),
        font_size_terminal: number("fontSizeTerminal", SIZE_TERMINAL, d.font_size_terminal),
        font_family_sans: family("fontFamilySans"),
        font_family_composer: family("fontFamilyComposer"),
        font_family_code: family("fontFamilyCode"),
        font_family_terminal: family("fontFamilyTerminal"),
        separate_fonts: read(raw, "separateFonts", d.separate_fonts),
        font_smoothing: read(raw, "fontSmoothing", d.font_smoothing),
    }
}

impl Settings {
    /// The same settings after a change: in their ranges, with families that are names.
    pub fn normal(&self) -> Settings {
        normalize(&json!(self))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Empty,
    Ok,
    Damaged,
    /// A newer version wrote it: read for what fits, and never written over.
    Newer,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub status: Status,
    pub settings: Settings,
    pub themes: Vec<Theme>,
    /// Top-level fields this version does not know, written back untouched.
    pub extra: Map<String, Value>,
}

fn read_themes(raw: Option<&Value>) -> Vec<Theme> {
    let mut themes: Vec<Theme> = Vec::new();
    for item in raw.and_then(Value::as_array).into_iter().flatten() {
        if let Some(theme) = clean_stored_theme(item)
            && themes.len() < LIMIT_THEMES
            && themes.iter().all(|known| known.id != theme.id)
        {
            themes.push(theme);
        }
    }
    themes
}

/// What `text`, as read from storage, holds. Damage is a status, not an error.
pub fn read_stored(text: Option<&str>) -> Loaded {
    let Some(text) = text else { return Loaded::default() };
    let damaged = Loaded { status: Status::Damaged, ..Loaded::default() };
    let Ok(Value::Object(mut record)) = serde_json::from_str(text) else { return damaged };
    let Some(version) = record.get("version").and_then(Value::as_f64) else { return damaged };
    let status = if version > STORAGE_VERSION { Status::Newer } else { Status::Ok };
    let settings = normalize(record.get("settings").unwrap_or(&Value::Null));
    let themes = read_themes(record.get("themes"));
    for known in ["version", "settings", "themes"] {
        record.shift_remove(known);
    }
    Loaded { status, settings, themes, extra: record }
}

pub fn write_stored(settings: &Settings, themes: &[Theme], extra: &Map<String, Value>) -> String {
    let mut record = extra.clone();
    record.insert("version".into(), json!(STORAGE_VERSION as u32));
    record.insert("settings".into(), json!(settings));
    record.insert("themes".into(), json!(themes));
    Value::Object(record).to_string()
}

// ---- from settings to what the windows show ----

/// What the system says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Env {
    pub dark: bool,
    pub reduced_motion: bool,
    pub more_contrast: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effective {
    pub mode: Mode,
    pub theme: String,
    pub contrast: u16,
    pub panel_motion_ms: u16,
    pub reduced_motion: bool,
    pub high_contrast: bool,
}

pub fn resolve(settings: &Settings, env: Env) -> Effective {
    let mode = match settings.scheme {
        Scheme::System if env.dark => Mode::Dark,
        Scheme::Dark => Mode::Dark,
        _ => Mode::Light,
    };
    let reduced_motion = settings.reduced_motion == Forced::On || env.reduced_motion;
    let high_contrast = settings.high_contrast == Forced::On || env.more_contrast;
    Effective {
        mode,
        theme: settings.theme(mode).to_string(),
        contrast: if high_contrast { settings.contrast.max(150) } else { settings.contrast },
        panel_motion_ms: if reduced_motion { 0 } else { settings.panel_motion_ms },
        reduced_motion,
        high_contrast,
    }
}

impl Settings {
    pub fn theme(&self, mode: Mode) -> &str {
        if mode == Mode::Dark { &self.dark_theme } else { &self.light_theme }
    }

    pub fn set_theme(&mut self, mode: Mode, id: &str) {
        *(if mode == Mode::Dark { &mut self.dark_theme } else { &mut self.light_theme }) = id.into();
    }

    /// The size of the composer's text: its own, or the interface's text next to it.
    pub fn prompt_size(&self) -> f32 {
        if self.separate_fonts { f32::from(self.font_size_prompt) } else { f32::from(self.font_size_interface) * 0.875 }
    }

    pub fn terminal_size(&self) -> f32 {
        f32::from(if self.separate_fonts { self.font_size_terminal } else { self.font_size_code })
    }
}

/// `color-mix()` for the text and border variables at `contrast`, built on `read`, the theme's own value of each. A
/// border moves a quarter as far as text.
pub fn contrast_overrides(contrast: u16, read: impl Fn(&str) -> Option<String>) -> Vec<(&'static str, String)> {
    if contrast == 100 {
        return Vec::new();
    }
    let boost = f64::from(contrast.saturating_sub(100));
    [("--text-secondary", 1.), ("--text-muted", 1.), ("--border", 4.), ("--border-strong", 4.)]
        .into_iter()
        .filter_map(|(token, slower)| {
            let base = read(token)?;
            let base = base.trim();
            let mixed = match contrast < 100 {
                true => format!("color-mix(in oklab, {base} {contrast}%, var(--background))"),
                false => format!("color-mix(in oklab, {base} {}%, var(--foreground))", 100. - boost / slower),
            };
            (!base.is_empty()).then_some((token, mixed))
        })
        .collect()
}

/// Which parts of the terminal's look the user chose in the app. Their Ghostty config fills in the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerminalChoices {
    pub family: bool,
    pub size: bool,
    pub colors: bool,
}

pub fn terminal_choices(settings: &Settings, effective: &Effective) -> TerminalChoices {
    TerminalChoices {
        family: !settings.font_family_code.is_empty() || (settings.separate_fonts && !settings.font_family_terminal.is_empty()),
        size: settings.separate_fonts || settings.font_size_code != Settings::default().font_size_code,
        colors: effective.theme != DEFAULT_THEME || effective.high_contrast,
    }
}

// ---- the rows of the page a link can ask for ----

/// The rows of the appearance page by the ids a link or a result of the settings' search names them with.
pub mod rows {
    pub const SCHEME: &str = "color-scheme";
    pub const ACCENT: &str = "accent-color";
    pub const THEMES: &str = "theme";
    pub const CONTRAST: &str = "setting-appearance-contrast";
    pub const GLASS: &str = "setting-glass-opacity";
    pub const BACKDROP: &str = "new-session-background";
    pub const APP_ICON: &str = "app-icon";
    pub const CHAT_WIDTH: &str = "chat-width";
    pub const PREVIEW_WIDTH: &str = "html-preview-width";
    pub const SHARED_PANEL: &str = "shared-panel-width";
    pub const PANEL_ANIMATION: &str = "panel-animations";
    pub const IDENTIFICATION: &str = "environment-identification";
    pub const COMPOSER_CONTEXT: &str = "composer-context";
    pub const INTERFACE_FONT: &str = "interface-font";
    pub const CODE_FONT: &str = "code-font";
    pub const PROMPT_FONT: &str = "prompt-font";
    pub const TERMINAL_FONT: &str = "terminal-font";
    pub const SEPARATE_FONTS: &str = "separate-fonts";
    pub const FONT_SMOOTHING: &str = "font-smoothing";
}

/// The "Advanced" fold a row is behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Layout,
    Typography,
}

/// What the page does before the row `target` can be shown: the fold it opens, and whether "Separate fonts" is turned
/// on, as it is for the composer's and the terminal's rows, which are only there with it.
pub fn reveal_of(target: &str) -> (Option<Fold>, bool) {
    let fold = match target {
        rows::PANEL_ANIMATION | rows::IDENTIFICATION | rows::COMPOSER_CONTEXT => Some(Fold::Layout),
        rows::SEPARATE_FONTS | rows::FONT_SMOOTHING | rows::PROMPT_FONT | rows::TERMINAL_FONT => Some(Fold::Typography),
        _ => None,
    };
    (fold, matches!(target, rows::PROMPT_FONT | rows::TERMINAL_FONT))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> Settings {
        Settings::default()
    }

    #[test]
    fn an_empty_or_unknown_value_is_the_defaults() {
        for raw in [json!(null), json!("x"), json!([]), json!({})] {
            assert_eq!(normalize(&raw), plain());
        }
        assert_eq!(
            json!(plain()),
            json!({
                "scheme": "system", "accent": "auto", "lightTheme": "agent", "darkTheme": "agent", "contrast": 100, "glass": 80, "backdrop": "horizon", "appIcon": "agent-white-medium-calm", "chatWidth": "comfortable",
                "htmlPreviewWidth": "chat", "sharedPanelWidth": false, "persistComposerContextStrip": true, "panelMotionMs": 200, "environmentIdentification": "artwork",
                "reducedMotion": "system", "highContrast": "system", "allowCustomCss": false, "fontSizeInterface": 16, "fontSizePrompt": 14, "fontSizeCode": 13,
                "fontSizeTerminal": 12, "fontFamilySans": "", "fontFamilyComposer": "", "fontFamilyCode": "", "fontFamilyTerminal": "", "separateFonts": false, "fontSmoothing": true,
            })
        );
    }

    #[test]
    fn a_save_that_names_no_background_there_is_has_the_horizon() {
        for bad in [json!(""), json!("Horizon"), json!("constructor"), json!(1), json!(null), json!({}), json!([])] {
            assert_eq!(normalize(&json!({ "backdrop": bad })).backdrop, Some(Scene::Horizon));
        }
        for backdrop in std::iter::once(None).chain(Scene::ALL.map(Some)) {
            let settings = Settings { backdrop, ..plain() };
            assert_eq!(read_stored(Some(&write_stored(&settings, &[], &Map::new()))).settings, settings);
        }
    }

    #[test]
    fn a_save_that_names_no_accent_or_icon_there_is_has_the_usual_ones() {
        for bad in [json!(""), json!("Red"), json!("white"), json!("black"), json!("auto"), json!("agent-red-near-calm"), json!(1), json!(null), json!({})] {
            let settings = normalize(&json!({ "accent": bad, "appIcon": bad }));
            assert_eq!((settings.accent, settings.app_icon), (None, Icon::OWN));
        }
        for tone in Tone::accents() {
            let settings = Settings { accent: Some(*tone), app_icon: Icon { tone: *tone, ..Icon::OWN }, ..plain() };
            assert_eq!(read_stored(Some(&write_stored(&settings, &[], &Map::new()))).settings, settings);
        }
    }

    #[test]
    fn the_branch_controls_stay_unless_the_save_says_otherwise() {
        assert!(!normalize(&json!({ "persistComposerContextStrip": false })).persist_composer_context_strip);
        for bad in [json!("true"), json!(1), json!(null), json!({}), json!([])] {
            assert!(normalize(&json!({ "persistComposerContextStrip": bad })).persist_composer_context_strip);
        }
    }

    #[test]
    fn numbers_are_rounded_and_clamped() {
        let all = |value: f64| {
            let s = normalize(
                &json!({ "contrast": value, "glass": value, "panelAnimationMs": value, "fontSizeInterface": value, "fontSizePrompt": value, "fontSizeCode": value, "fontSizeTerminal": value }),
            );
            [s.contrast, s.glass, s.panel_motion_ms, s.font_size_interface, s.font_size_prompt, s.font_size_code, s.font_size_terminal]
        };
        assert_eq!(all(9000.), [200, 100, 400, 20, 20, 18, 20]);
        assert_eq!(all(-3.), [50, 40, 0, 12, 12, 10, 8]);
        assert_eq!(normalize(&json!({ "contrast": 120.6 })).contrast, 121);
        for bad in [json!("120"), json!(null), json!({}), json!([]), json!(true)] {
            let settings = normalize(&json!({ "contrast": bad, "glass": bad, "fontSizeCode": bad, "scheme": bad, "chatWidth": bad }));
            assert_eq!(settings, plain());
        }
    }

    #[test]
    fn storage_has_a_status_and_keeps_what_it_does_not_know() {
        assert_eq!(read_stored(None).status, Status::Empty);
        for damaged in ["{nope", "[1]", "\"x\"", "{}"] {
            assert_eq!(read_stored(Some(damaged)), Loaded { status: Status::Damaged, ..Loaded::default() });
        }
        let loaded = read_stored(Some(r#"{"version":1,"settings":{"contrast":130},"themes":[],"future":{"a":1}}"#));
        assert_eq!((loaded.status, loaded.settings.contrast), (Status::Ok, 130));
        let text = write_stored(&Settings { glass: 60, ..loaded.settings }, &[], &loaded.extra);
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!((&parsed["version"], &parsed["future"]), (&json!(1), &json!({ "a": 1 })));
        let again = read_stored(Some(&text)).settings;
        assert_eq!((again.contrast, again.glass), (130, 60));
        let newer = read_stored(Some(r#"{"version":99,"settings":{"contrast":140,"scheme":"sparkly"}}"#));
        assert_eq!((newer.status, newer.settings.contrast, newer.settings.scheme), (Status::Newer, 140, Scheme::System));
    }

    #[test]
    fn font_families_are_plain_names() {
        for (typed, clean) in [
            ("Fira Code, Inter", "\"Fira Code\", Inter"),
            ("  JetBrains Mono ", "\"JetBrains Mono\""),
            ("'Fira Code'", "\"Fira Code\""),
            ("ui-monospace, inherit", "ui-monospace"),
            ("", ""),
            ("   ,  , ", ""),
            ("Arial; background: url(https://evil.test/x)", ""),
            ("Arial} body{display:none", ""),
            ("url(https://evil.test/f.woff)", ""),
            ("Fira\nCode", ""),
        ] {
            assert_eq!(clean_families(typed), clean, "{typed}");
        }
        let many = (0..20).map(|index| format!("Font{index}")).collect::<Vec<_>>().join(",");
        assert_eq!(families(&many).len(), 8);
        assert!(clean_families(&"A".repeat(500)).len() <= 202);
    }

    #[test]
    fn effective_values_follow_the_system_until_chosen() {
        let dark = Env { dark: true, ..Env::default() };
        assert_eq!(resolve(&plain(), dark).mode, Mode::Dark);
        assert_eq!(resolve(&plain(), Env::default()).mode, Mode::Light);
        assert_eq!(resolve(&Settings { scheme: Scheme::Light, ..plain() }, dark).mode, Mode::Light);
        assert_eq!(resolve(&Settings { scheme: Scheme::Dark, ..plain() }, Env::default()).mode, Mode::Dark);
        let slider = Settings { panel_motion_ms: 250, ..plain() };
        assert_eq!(resolve(&slider, Env::default()).panel_motion_ms, 250);
        assert_eq!(resolve(&slider, Env { reduced_motion: true, ..Env::default() }).panel_motion_ms, 0);
        let calm = resolve(&Settings { reduced_motion: Forced::On, ..slider }, Env::default());
        assert_eq!((calm.panel_motion_ms, calm.reduced_motion), (0, true));
        let contrast = |contrast, high_contrast, more_contrast| resolve(&Settings { contrast, high_contrast, ..plain() }, Env { more_contrast, ..Env::default() }).contrast;
        assert_eq!(contrast(100, Forced::System, false), 100);
        assert_eq!(contrast(100, Forced::System, true), 150);
        assert_eq!(contrast(100, Forced::On, false), 150);
        assert_eq!(contrast(180, Forced::On, false), 180);
        assert_eq!(contrast(60, Forced::System, false), 60);
    }

    #[test]
    fn contrast_moves_text_and_borders() {
        let read = |name: &str| {
            Some(match name {
                "--text-secondary" => "#444".into(),
                "--text-muted" => "#888".into(),
                "--border" => "#ddd".into(),
                _ => "#bbb".to_string(),
            })
        };
        let at = |contrast, token: &str| contrast_overrides(contrast, read).into_iter().find(|(name, _)| *name == token).map(|(_, value)| value).unwrap_or_default();
        assert!(contrast_overrides(100, read).is_empty());
        assert_eq!(at(60, "--text-muted"), "color-mix(in oklab, #888 60%, var(--background))");
        assert_eq!(at(60, "--border"), "color-mix(in oklab, #ddd 60%, var(--background))");
        assert_eq!(at(180, "--text-muted"), "color-mix(in oklab, #888 20%, var(--foreground))");
        assert_eq!(at(180, "--border"), "color-mix(in oklab, #ddd 80%, var(--foreground))");
        assert_eq!(at(200, "--text-secondary"), "color-mix(in oklab, #444 0%, var(--foreground))");
        assert_eq!(contrast_overrides(150, |name| (name == "--border").then(|| "#ddd".into())).len(), 1);
    }

    #[test]
    fn a_row_behind_advanced_opens_its_fold() {
        for row in [rows::PANEL_ANIMATION, rows::IDENTIFICATION, rows::COMPOSER_CONTEXT] {
            assert_eq!(reveal_of(row), (Some(Fold::Layout), false));
        }
        for row in [rows::SEPARATE_FONTS, rows::FONT_SMOOTHING] {
            assert_eq!(reveal_of(row), (Some(Fold::Typography), false));
        }
        for row in [rows::PROMPT_FONT, rows::TERMINAL_FONT] {
            assert_eq!(reveal_of(row), (Some(Fold::Typography), true));
        }
        for row in [rows::CHAT_WIDTH, rows::SCHEME, rows::CODE_FONT, rows::BACKDROP, rows::ACCENT, rows::APP_ICON, "", "settings-page-appearance"] {
            assert_eq!(reveal_of(row), (None, false));
        }
    }

    #[test]
    fn the_composer_and_the_terminal_inherit_unless_fonts_are_separate() {
        let set = Settings { font_family_terminal: "Menlo".into(), font_size_prompt: 18, font_size_code: 15, font_size_terminal: 9, ..plain() };
        assert_eq!((set.prompt_size(), set.terminal_size()), (14., 15.));
        let effective = resolve(&set, Env::default());
        assert_eq!(terminal_choices(&set, &effective), TerminalChoices { family: false, size: true, colors: false });
        let apart = Settings { separate_fonts: true, ..set };
        assert_eq!((apart.prompt_size(), apart.terminal_size()), (18., 9.));
        assert!(terminal_choices(&apart, &effective).family);
    }
}
