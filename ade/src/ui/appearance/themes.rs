//! Themes as data: the built-ins, the colors a theme may hold, and reading a theme from a file: Agent's own, T3 Code's,
//! a VS Code theme or a Ghostty one (`appearance-themes.ts`). A theme's CSS is cleaned
//! wherever it comes from (`css`).

use std::collections::{BTreeMap, BTreeSet};

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::css;
use super::legible::luminance;
use crate::look::color;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Light,
    Dark,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Light, Mode::Dark];

    pub fn name(self) -> &'static str {
        if self == Mode::Dark { "dark" } else { "light" }
    }

    pub fn other(self) -> Mode {
        if self == Mode::Dark { Mode::Light } else { Mode::Dark }
    }

    fn read(value: Option<&Value>) -> Option<Mode> {
        Mode::ALL.into_iter().find(|mode| value.and_then(Value::as_str) == Some(mode.name()))
    }
}

/// Kit token (`background`, `sidebar.background`, ...) to a literal CSS color or `ACCENT[aa]`.
pub type Palette = BTreeMap<String, String>;

/// Syntax class to a color.
pub type Syntax = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SyntaxSides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Syntax>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dark: Option<Syntax>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    #[serde(skip)]
    pub builtin: bool,
    /// Read from this computer's themes folder: it changes there, not in this window.
    #[serde(skip)]
    pub published: bool,
    /// Which image a published theme has beside it.
    #[serde(skip)]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Palette>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dark: Option<Palette>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub syntax: Option<SyntaxSides>,
}

impl Theme {
    pub fn palette(&self, mode: Mode) -> Option<&Palette> {
        if mode == Mode::Dark { self.dark.as_ref() } else { self.light.as_ref() }
    }

    pub fn set_palette(&mut self, mode: Mode, palette: Palette) {
        *(if mode == Mode::Dark { &mut self.dark } else { &mut self.light }) = Some(palette);
    }

    pub fn supports(&self, mode: Mode) -> bool {
        self.palette(mode).is_some()
    }

    /// The user's own: it can be renamed, changed and deleted.
    pub fn own(&self) -> bool {
        !self.builtin && !self.published
    }

    pub fn syntax(&self, mode: Mode) -> Option<&Syntax> {
        let sides = self.syntax.as_ref()?;
        if mode == Mode::Dark { sides.dark.as_ref() } else { sides.light.as_ref() }
    }

    fn has_colors(&self) -> bool {
        Mode::ALL.iter().any(|mode| self.palette(*mode).is_some_and(|palette| !palette.is_empty()))
    }
}

/// The kit tokens a palette may set, the variable each becomes, and its name on the page.
pub const TOKENS: [(&str, &str, &str); 17] = [
    ("background", "--background", "Background"),
    ("foreground", "--foreground", "Text"),
    ("sidebar.background", "--surface", "Sidebar"),
    ("popover.background", "--surface-raised", "Menus and panels"),
    ("muted.background", "--surface-muted", "Muted surface"),
    ("secondary.foreground", "--text-secondary", "Secondary text"),
    ("muted.foreground", "--text-muted", "Muted text"),
    ("border", "--border", "Border"),
    ("input.border", "--border-strong", "Input border"),
    ("primary.background", "--accent", "Accent"),
    ("primary.foreground", "--accent-foreground", "Text on accent"),
    ("ring", "--focus-outline", "Focus ring"),
    ("selection.background", "--selection", "Selection"),
    ("danger.background", "--danger", "Danger"),
    ("success.background", "--success", "Success"),
    ("warning.background", "--warning", "Warning"),
    ("info.background", "--info", "Info"),
];

pub fn is_token(name: &str) -> bool {
    TOKENS.iter().any(|(token, ..)| *token == name)
}

const SYNTAX: [&str; 9] = ["keyword", "string", "comment", "number", "function", "type", "variable", "constant", "operator"];

const LIMIT_FILE: usize = 512 * 1024;
pub const LIMIT_NAME: usize = 48;
pub const LIMIT_THEMES: usize = 100;

// ---- colors ----

/// Whether `text` is a color that cannot reference anything: a literal, `ACCENT[aa]`, or a `color-mix()` of those.
pub fn is_color(text: &str) -> bool {
    color_at(text, 0)
}

fn color_at(text: &str, depth: usize) -> bool {
    if text.is_empty() || text.encode_utf16().count() > 200 || depth > 3 {
        return false;
    }
    let text = text.trim();
    let hex = |digits: &str| digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    if let Some(digits) = text.strip_prefix('#') {
        return matches!(digits.len(), 3 | 4 | 6 | 8) && hex(digits);
    }
    if let Some(alpha) = text.strip_prefix("ACCENT") {
        return alpha.is_empty() || (alpha.len() == 2 && hex(alpha) && alpha == alpha.to_ascii_lowercase());
    }
    let lower = text.to_ascii_lowercase();
    if color::is_name(&lower) {
        return true;
    }
    let Some((function, arguments)) = lower.strip_suffix(')').and_then(|text| text.split_once('(')) else { return false };
    match function {
        "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch" => {
            let plain = |letter: char| letter.is_ascii_alphanumeric() || letter.is_whitespace() || "%.,/+-".contains(letter);
            // `from` makes a color out of another, and `currentcolor` is the text color of whatever it is used on: a
            // background written with it is its own text, whatever the palette says its text is.
            let refers = ["url", "var", "calc", "env", "attr", "from", "currentcolor"].iter().any(|word| arguments.contains(word));
            (1..=80).contains(&arguments.chars().count()) && arguments.chars().all(plain) && !refers
        }
        "color-mix" => {
            // The text itself, not in lower case: `ACCENT` is written in capitals.
            let inner = &text[function.len() + 1..text.len() - 1];
            let parts = color::split(inner);
            let [space, first, second] = parts.as_slice() else { return false };
            is_space(space) && [first, second].into_iter().all(|part| color_at(color::share(part).0, depth + 1))
        }
        _ => false,
    }
}

/// `in oklab`, `in hsl longer hue`.
fn is_space(text: &str) -> bool {
    let words: Vec<String> = text.split_whitespace().map(str::to_ascii_lowercase).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let name = |name: &str| name.bytes().all(|letter| letter.is_ascii_alphanumeric() || letter == b'-');
    match words.as_slice() {
        ["in", space] => name(space),
        ["in", space, "shorter" | "longer" | "increasing" | "decreasing", "hue"] => name(space),
        _ => false,
    }
}

// ---- built-ins ----

pub const DEFAULT_THEME: &str = "agent";

fn tinted(mode: Mode, hue: u16) -> Palette {
    let c = |lightness: f32, chroma: f32| format!("oklch({lightness} {chroma} {hue})");
    let colors = match mode {
        Mode::Light => [
            c(0.985, 0.008),
            c(0.24, 0.03),
            c(0.965, 0.014),
            c(0.995, 0.004),
            c(0.94, 0.018),
            c(0.4, 0.03),
            c(0.5, 0.03),
            c(0.9, 0.016),
            c(0.82, 0.024),
            c(0.5, 0.16),
            "#ffffff".into(),
            c(0.58, 0.16),
            format!("oklch(0.8 0.1 {hue} / 40%)"),
            "oklch(0.55 0.2 27)".into(),
            "oklch(0.55 0.14 150)".into(),
            "oklch(0.7 0.15 75)".into(),
            "oklch(0.55 0.13 240)".into(),
        ],
        Mode::Dark => [
            c(0.17, 0.02),
            c(0.96, 0.01),
            c(0.2, 0.024),
            c(0.24, 0.026),
            c(0.29, 0.03),
            c(0.86, 0.016),
            c(0.74, 0.02),
            c(0.32, 0.03),
            c(0.4, 0.04),
            c(0.72, 0.15),
            c(0.15, 0.03),
            c(0.7, 0.15),
            format!("oklch(0.6 0.12 {hue} / 45%)"),
            "oklch(0.68 0.19 25)".into(),
            "oklch(0.75 0.15 150)".into(),
            "oklch(0.82 0.15 85)".into(),
            "oklch(0.72 0.12 240)".into(),
        ],
    };
    TOKENS.iter().map(|(token, ..)| token.to_string()).zip(colors).collect()
}

const TINTED: [(&str, &str, u16); 4] = [("grove", "Grove", 150), ("ocean", "Ocean", 235), ("ember", "Ember", 45), ("iris", "Iris", 290)];

/// `agent` is the colors the app ships with: its palettes are empty, so nothing is written over them.
pub fn builtins() -> &'static [Theme] {
    static BUILTINS: std::sync::LazyLock<Vec<Theme>> = std::sync::LazyLock::new(|| {
        let theme = |id: &str, name: &str, light, dark| Theme { id: id.into(), name: name.into(), builtin: true, light: Some(light), dark: Some(dark), ..Theme::default() };
        let tinted = TINTED.iter().map(|(id, name, hue)| theme(id, name, tinted(Mode::Light, *hue), tinted(Mode::Dark, *hue)));
        std::iter::once(theme(DEFAULT_THEME, "Agent", Palette::new(), Palette::new())).chain(tinted).collect()
    });
    &BUILTINS
}

fn is_reserved(id: &str) -> bool {
    ["system", "light", "dark"].contains(&id) || builtins().iter().any(|theme| theme.id == id)
}

// ---- names and ids ----

/// Lowercase letters, numbers and hyphens, not a hyphen first.
pub fn is_id(id: &str, most: usize) -> bool {
    let plain = |letter: u8| letter.is_ascii_lowercase() || letter.is_ascii_digit();
    id.len() <= most && id.bytes().next().is_some_and(plain) && id.bytes().all(|letter| plain(letter) || letter == b'-')
}

/// Marks that a decomposed letter carries: Unicode's combining blocks, enough for the names people give.
fn is_mark(letter: char) -> bool {
    matches!(letter, '\u{300}'..='\u{36f}' | '\u{483}'..='\u{489}' | '\u{591}'..='\u{5bd}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{3099}'..='\u{309a}' | '\u{fe20}'..='\u{fe2f}')
}

fn is_latin(letter: char) -> bool {
    letter.is_ascii_alphanumeric()
        || matches!(letter, 'ª' | 'º' | '\u{c0}'..='\u{2b8}' | '\u{1d00}'..='\u{1d25}' | '\u{1e00}'..='\u{1eff}' | '\u{2c60}'..='\u{2c7f}' | '\u{a722}'..='\u{a7ff}' | '\u{ab30}'..='\u{ab64}' | '\u{fb00}'..='\u{fb06}' | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}')
}

pub fn id_from_name(name: &str) -> String {
    let label = ComposingNormalizerBorrowed::new_nfc().normalize(name.trim()).to_lowercase();
    if label.is_empty() {
        return "custom-theme".into();
    }
    let mut folded = String::new();
    for letter in label.chars() {
        match letter {
            'ł' => folded.push('l'),
            'ø' => folded.push('o'),
            'đ' => folded.push('d'),
            'ß' => folded.push_str("ss"),
            'æ' => folded.push_str("ae"),
            'œ' => folded.push_str("oe"),
            _ => folded.push(letter),
        }
    }
    let folded: String = DecomposingNormalizerBorrowed::new_nfd().normalize(&folded).chars().filter(|letter| !is_mark(*letter)).collect();
    let slug = folded.split(|letter: char| !letter.is_ascii_lowercase() && !letter.is_ascii_digit()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join("-");
    if !slug.is_empty() && folded.chars().all(|letter| !letter.is_alphanumeric() || is_latin(letter)) {
        return cut(&slug, LIMIT_NAME);
    }
    let hash = label.encode_utf16().fold(2_166_136_261u32, |hash, unit| (hash ^ u32::from(unit)).wrapping_mul(16_777_619));
    let hashed = format!("theme-{}", base36(hash));
    let room = LIMIT_NAME - hashed.len() - 1;
    let tail = slug[slug.len().saturating_sub(room)..].trim_start_matches('-');
    if tail.is_empty() { hashed } else { format!("{hashed}-{tail}") }
}

fn base36(mut number: u32) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit(number % 36, 36).unwrap_or('0'));
        number /= 36;
        if number == 0 {
            return digits.into_iter().rev().collect();
        }
    }
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

pub fn is_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.encode_utf16().count() <= LIMIT_NAME
}

/// An id and name not yet taken in `taken`: `night`, then `night-2` / `Night 2`, `night-3` ...
pub fn fresh_identity(name: &str, taken: &[Theme], id: Option<&str>) -> (String, String) {
    let base = id.map_or_else(|| id_from_name(name), str::to_string);
    let names: BTreeSet<String> = taken.iter().map(|theme| theme.name.to_lowercase()).collect();
    let free = |id: &str, name: &str| !is_reserved(id) && taken.iter().all(|theme| theme.id != id) && !names.contains(&name.to_lowercase());
    if free(&base, name) {
        return (base, name.into());
    }
    let numbered = |number: usize| {
        let (tail, label) = (format!("-{number}"), format!(" {number}"));
        (format!("{}{tail}", cut(&base, LIMIT_NAME - tail.len())), format!("{}{label}", cut(name, LIMIT_NAME - label.len())))
    };
    (2..).map(numbered).find(|(id, name)| free(id, name)).unwrap_or_default()
}

// ---- stored themes ----

/// A palette from untrusted data: only known tokens with literal colors. `dropped` names what was left out.
fn clean_palette(value: &Value, dropped: &mut Vec<String>) -> Palette {
    let mut palette = Palette::new();
    for (token, color) in value.as_object().into_iter().flatten() {
        match color.as_str().filter(|color| is_token(token) && is_color(color)) {
            Some(color) => drop(palette.insert(token.clone(), color.trim().into())),
            None => dropped.push(token.clone()),
        }
    }
    palette
}

fn clean_syntax(value: Option<&Value>) -> Option<Syntax> {
    let mut syntax = Syntax::new();
    for (name, raw) in value.and_then(Value::as_object).into_iter().flatten() {
        let color = raw.get("color").unwrap_or(raw).as_str();
        if let Some(color) = color.filter(|color| SYNTAX.contains(&name.as_str()) && is_color(color)) {
            syntax.insert(name.clone(), color.trim().into());
        }
    }
    (!syntax.is_empty()).then_some(syntax)
}

fn clean_sides(value: Option<&Value>) -> Option<SyntaxSides> {
    let side = |mode: &str| clean_syntax(value.and_then(|value| value.get(mode)));
    let sides = SyntaxSides { light: side("light"), dark: side("dark") };
    (sides != SyntaxSides::default()).then_some(sides)
}

/// The CSS of a file or of the store, cleaned, and how much of it was left out: storage is not trusted either.
fn css_of(value: &Value) -> (Option<String>, usize) {
    let cleaned = css::sanitize(value.get("css").and_then(Value::as_str).unwrap_or_default());
    (Some(cleaned.css).filter(|css| !css.is_empty()), cleaned.removed.len())
}

/// A theme from the store, or None when it is not one.
pub fn clean_stored_theme(value: &Value) -> Option<Theme> {
    let id = value.get("id")?.as_str().filter(|id| is_id(id, LIMIT_NAME) && !is_reserved(id))?;
    let name = value.get("name")?.as_str().filter(|name| is_name(name))?;
    let palette = |mode: Mode| value.get(mode.name()).map(|palette| clean_palette(palette, &mut Vec::new()));
    let theme =
        Theme { id: id.into(), name: name.trim().into(), light: palette(Mode::Light), dark: palette(Mode::Dark), css: css_of(value).0, syntax: clean_sides(value.get("syntax")), ..Theme::default() };
    (theme.light.is_some() || theme.dark.is_some()).then_some(theme)
}

// ---- import and export ----

/// The end of the string that opens at `from`, after its closing quote.
fn string_end(text: &[u8], from: usize) -> usize {
    let mut at = from + 1;
    while at < text.len() && text[at] != b'"' {
        at += if text[at] == b'\\' { 2 } else { 1 };
    }
    (at + 1).min(text.len())
}

/// JSON with comments and trailing commas, as VS Code themes are written.
pub(super) fn parse_jsonc(text: &str) -> Result<Value, serde_json::Error> {
    let text = text.trim_start_matches('\u{feff}').as_bytes();
    let mut plain = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        match (text[at], text.get(at + 1)) {
            (b'"', _) => {
                let end = string_end(text, at);
                plain.extend_from_slice(&text[at..end]);
                at = end;
            }
            (b'/', Some(b'/')) => at += text[at..].iter().position(|letter| *letter == b'\n').unwrap_or(text.len() - at),
            (b'/', Some(b'*')) => at = text[at + 2..].windows(2).position(|pair| pair == b"*/").map_or(text.len(), |end| at + end + 4),
            (letter, _) => {
                plain.push(letter);
                at += 1;
            }
        }
    }
    let mut out = Vec::with_capacity(plain.len());
    let mut at = 0;
    while at < plain.len() {
        if plain[at] == b'"' {
            let end = string_end(&plain, at);
            out.extend_from_slice(&plain[at..end]);
            at = end;
            continue;
        }
        let next = plain[at + 1..].iter().find(|letter| !letter.is_ascii_whitespace());
        if plain[at] != b',' || !matches!(next, Some(b'}' | b']')) {
            out.push(plain[at]);
        }
        at += 1;
    }
    serde_json::from_slice(&out)
}

/// T3 Code's color roles, onto the kit tokens that play the same part.
const T3_ROLES: [(&str, &str); 18] = [
    ("canvas", "background"),
    ("text", "foreground"),
    ("chrome", "sidebar.background"),
    ("sidebar", "sidebar.background"),
    ("surfaceRaised", "popover.background"),
    ("muted", "muted.background"),
    ("secondaryForeground", "secondary.foreground"),
    ("secondaryLabel", "secondary.foreground"),
    ("textMuted", "muted.foreground"),
    ("border", "border"),
    ("input", "input.border"),
    ("accent", "primary.background"),
    ("accentForeground", "primary.foreground"),
    ("focus", "ring"),
    ("accentSurface", "selection.background"),
    ("error", "danger.background"),
    ("warning", "warning.background"),
    ("update", "info.background"),
];

/// VS Code's workbench colors; the first listed that the theme sets wins.
const VSCODE_COLORS: [(&str, &[&str]); 17] = [
    ("background", &["editor.background"]),
    ("foreground", &["editor.foreground", "foreground"]),
    ("sidebar.background", &["sideBar.background", "activityBar.background"]),
    ("popover.background", &["editorWidget.background", "menu.background", "dropdown.background"]),
    ("muted.background", &["list.hoverBackground", "input.background"]),
    ("secondary.foreground", &["sideBar.foreground", "editor.foreground"]),
    ("muted.foreground", &["descriptionForeground", "editorLineNumber.foreground"]),
    ("border", &["panel.border", "editorGroup.border", "contrastBorder"]),
    ("input.border", &["input.border", "dropdown.border", "panel.border"]),
    ("primary.background", &["button.background", "focusBorder"]),
    ("primary.foreground", &["button.foreground"]),
    ("ring", &["focusBorder"]),
    ("selection.background", &["editor.selectionBackground", "selection.background"]),
    ("danger.background", &["editorError.foreground", "errorForeground"]),
    ("success.background", &["editorGutter.addedBackground", "terminal.ansiGreen"]),
    ("warning.background", &["editorWarning.foreground", "editorOverviewRuler.warningForeground"]),
    ("info.background", &["editorInfo.foreground", "textLink.foreground"]),
];

/// TextMate scope prefixes to the syntax classes themes carry.
const SCOPES: [(&str, &str); 14] = [
    ("comment", "comment"),
    ("string", "string"),
    ("constant.numeric", "number"),
    ("keyword.operator", "operator"),
    ("keyword", "keyword"),
    ("storage", "keyword"),
    ("entity.name.function", "function"),
    ("support.function", "function"),
    ("entity.name.type", "type"),
    ("entity.name.class", "type"),
    ("support.class", "type"),
    ("support.type", "type"),
    ("constant", "constant"),
    ("variable", "variable"),
];

fn vscode_syntax(token_colors: Option<&Value>, notes: &mut Vec<String>) -> Option<Syntax> {
    let entries = token_colors?.as_array()?;
    let mut syntax = Syntax::new();
    for entry in entries {
        let Some(color) = entry["settings"]["foreground"].as_str().filter(|color| is_color(color)) else { continue };
        let scopes: Vec<&str> = match &entry["scope"] {
            Value::Array(scopes) => scopes.iter().filter_map(Value::as_str).collect(),
            Value::String(scopes) => scopes.split(',').collect(),
            _ => Vec::new(),
        };
        for scope in scopes.into_iter().map(str::trim) {
            let within = |prefix: &str| scope.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
            if let Some((_, kind)) = SCOPES.iter().find(|(prefix, _)| within(prefix)) {
                syntax.entry(kind.to_string()).or_insert_with(|| color.trim().into());
            }
        }
    }
    if !entries.is_empty() && syntax.is_empty() {
        notes.push("No syntax colors matched the classes Agent knows.".into());
    }
    (!syntax.is_empty()).then_some(syntax)
}

/// What a file says of a theme, before its name and id are checked.
#[derive(Default)]
struct Draft {
    name: Option<Value>,
    id: Option<Value>,
    /// Its colors; the rest of `theme` is filled in at the end.
    theme: Theme,
    /// How much of its CSS was left out.
    left_out: usize,
}

impl Draft {
    fn of(file: &Value) -> Draft {
        let (css, left_out) = css_of(file);
        Draft { name: file.get("name").cloned(), id: file.get("id").cloned(), theme: Theme { css, syntax: clean_sides(file.get("syntax")), ..Theme::default() }, left_out }
    }
}

fn from_kit(file: &Value, notes: &mut Vec<String>) -> Result<Draft, String> {
    let mode = Mode::read(file.get("mode")).ok_or("A theme needs a mode of \"light\" or \"dark\".")?;
    let colors = file.get("colors").filter(|colors| colors.is_object()).ok_or("A theme needs a colors object.")?;
    let mut draft = Draft::of(file);
    let mut dropped = Vec::new();
    draft.theme.set_palette(mode, clean_palette(colors, &mut dropped));
    if !dropped.is_empty() {
        notes.push(format!("Left out colors that are not literal or have no token here: {}.", dropped.join(", ")));
    }
    let other = mode.other();
    if let Some(colors) = file.get("variants").and_then(|variants| variants.get(other.name())).filter(|colors| colors.is_object()) {
        let mut lost = Vec::new();
        draft.theme.set_palette(other, clean_palette(colors, &mut lost));
        if !lost.is_empty() {
            notes.push(format!("Left out {} colors: {}.", other.name(), lost.join(", ")));
        }
    }
    Ok(draft)
}

fn from_t3(file: &Value, notes: &mut Vec<String>) -> Result<Draft, String> {
    if let Some(version) = file.get("version").filter(|version| version.as_f64() != Some(1.)) {
        let version = version.as_str().map_or_else(|| version.to_string(), str::to_string);
        return Err(format!("This theme file uses version {version}; only version 1 is understood."));
    }
    let mode = Mode::read(file.get("appearance")).ok_or("A theme needs an appearance of \"light\" or \"dark\".")?;
    let colors = file.get("colors").filter(|colors| colors.is_object());
    let base = seeded(mode, file.get("canvas"), file.get("accent"));
    if base.is_none() && colors.is_none() {
        return Err("A theme needs a colors object, or a canvas and an accent.".into());
    }
    let mut lost = Vec::new();
    let mut roles = |palette: &mut Palette, colors: Option<&Value>| {
        for (role, token) in T3_ROLES {
            let Some(color) = colors.and_then(|colors| colors.get(role)) else { continue };
            match color.as_str().filter(|color| is_color(color)) {
                Some(color) => drop(palette.insert(token.into(), color.trim().into())),
                None => lost.push(role),
            }
        }
    };
    let mut draft = Draft::of(file);
    let mut palette = base.unwrap_or_default();
    roles(&mut palette, colors);
    draft.theme.set_palette(mode, palette);
    if let Some(colors) = file.get("variants").and_then(|variants| variants.get(mode.other().name())) {
        let mut palette = Palette::new();
        roles(&mut palette, Some(colors));
        draft.theme.set_palette(mode.other(), palette);
    }
    if !lost.is_empty() {
        notes.push(format!("Left out colors that are not literal: {}.", lost.join(", ")));
    }
    Ok(draft)
}

fn from_vscode(file: &Value, notes: &mut Vec<String>, stem: Option<&str>) -> Result<Draft, String> {
    let kind = file.get("type").and_then(Value::as_str).unwrap_or("dark").to_ascii_lowercase();
    let mode = if kind == "light" || kind == "hclight" { Mode::Light } else { Mode::Dark };
    let colors = file.get("colors").filter(|colors| colors.is_object()).ok_or("A theme needs a colors object.")?;
    if file.get("include").is_some() {
        notes.push("This theme includes another file (include), which a pasted text cannot follow; only its own colors are imported.".into());
    }
    let mut palette = Palette::new();
    for (token, keys) in VSCODE_COLORS {
        for key in keys {
            let Some(color) = colors.get(*key) else { continue };
            if let Some(color) = color.as_str().filter(|color| is_color(color)) {
                palette.insert(token.into(), color.trim().into());
                break;
            }
            notes.push(format!("Left out {key}: not a literal color."));
        }
    }
    let name = file.get("name").cloned().unwrap_or_else(|| stem.unwrap_or("Imported theme").into());
    let mut draft = Draft { name: Some(name), ..Draft::default() };
    draft.theme.set_palette(mode, palette);
    if let Some(syntax) = vscode_syntax(file.get("tokenColors").or_else(|| file.get("settings")), notes) {
        let (light, dark) = if mode == Mode::Light { (Some(syntax), None) } else { (None, Some(syntax)) };
        draft.theme.syntax = Some(SyntaxSides { light, dark });
    }
    Ok(draft)
}

// ---- Ghostty ----
// A Ghostty theme is a terminal's: a background, a text color, a selection and sixteen colors by number. The interface
// is made of the first two, with every grey of the app's own palette at the same place between them, and red, green,
// yellow and blue of the sixteen are danger, success, warning and info.

type Channels = [u8; 3];

/// Where the app's own palette has each grey between its background, 0, and its text, 1: light and dark.
const GREYS: [(&str, f64, f64); 7] = [
    ("sidebar.background", 0.01, 0.),
    ("popover.background", 0., 0.07),
    ("muted.background", 0.04, 0.16),
    ("secondary.foreground", 0.74, 0.87),
    ("muted.foreground", 0.61, 0.66),
    ("border", 0.1, 0.08),
    ("input.border", 0.18, 0.15),
];

const ANSI: [(&str, u32); 4] = [("danger.background", 1), ("success.background", 2), ("warning.background", 3), ("info.background", 4)];

fn light_of(color: Channels) -> f64 {
    luminance(color.map(|channel| f64::from(channel) / 255.))
}

fn hex([r, g, b]: Channels) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Background and text with every grey of the app's own palette at its place between them.
fn greys(background: Channels, foreground: Channels, dark: bool) -> Palette {
    let mut palette = Palette::from([("background".to_string(), hex(background)), ("foreground".to_string(), hex(foreground))]);
    for (token, light, deep) in GREYS {
        let at = if dark { deep } else { light };
        let mixed = [0, 1, 2].map(|index| {
            let (from, to) = (f64::from(background[index]), f64::from(foreground[index]));
            (from + (to - from) * at + 0.5).floor() as u8
        });
        palette.insert(token.into(), hex(mixed));
    }
    palette
}

/// The palette a T3 Code theme means by a canvas and an accent alone, or None without both as hex.
fn seeded(mode: Mode, canvas: Option<&Value>, accent: Option<&Value>) -> Option<Palette> {
    let read = |value: Option<&Value>| value.and_then(Value::as_str).filter(|value| value.trim().starts_with('#')).and_then(ghostty_color);
    let (background, ink) = (read(canvas)?, read(accent)?);
    let on = |color: Channels| if light_of(color) < 0.18 { [250; 3] } else { [23; 3] };
    let mut palette = greys(background, on(background), mode == Mode::Dark);
    for (token, value) in [("primary.background", hex(ink)), ("primary.foreground", hex(on(ink))), ("ring", hex(ink)), ("selection.background", format!("{}59", hex(ink)))] {
        palette.insert(token.into(), value);
    }
    Some(palette)
}

/// A color as Ghostty's themes write one: six or three hex digits, with or without `#`.
fn ghostty_color(value: &str) -> Option<Channels> {
    let value = value.trim();
    let digits = value.strip_prefix('#').unwrap_or(value);
    if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |at: usize| u8::from_str_radix(&digits[at..at + 1], 16).ok();
    match digits.len() {
        3 => Some([digit(0)? * 17, digit(1)? * 17, digit(2)? * 17]),
        6 => Some([digit(0)? * 16 + digit(1)?, digit(2)? * 16 + digit(3)?, digit(4)? * 16 + digit(5)?]),
        _ => None,
    }
}

/// The `key = value` lines of a Ghostty theme, and its numbered colors.
fn ghostty_entries(text: &str) -> (BTreeMap<&str, &str>, BTreeMap<u32, &str>) {
    let (mut colors, mut numbered) = (BTreeMap::new(), BTreeMap::new());
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        if !key.starts_with(|letter: char| letter.is_ascii_lowercase()) || !is_id(key, usize::MAX) {
            continue;
        }
        let value = value.trim().trim_matches('"');
        if key != "palette" {
            colors.insert(key, value);
        } else if let Some((number, color)) = value.split_once('=')
            && let number = number.trim_end()
            && number.len() <= 3
            && let Ok(number) = number.parse()
        {
            numbered.insert(number, color.trim());
        }
    }
    (colors, numbered)
}

/// None for a text without anything of such a theme.
fn from_ghostty(text: &str, notes: &mut Vec<String>, stem: Option<&str>) -> Option<Result<Draft, String>> {
    let (colors, numbered) = ghostty_entries(text);
    if !colors.contains_key("background") && !colors.contains_key("foreground") && numbered.is_empty() {
        return None;
    }
    let mut lost = Vec::new();
    let mut read = |label: &str, value: Option<&&str>| {
        let color = value.and_then(|value| ghostty_color(value));
        if value.is_some() && color.is_none() {
            lost.push(label.to_string());
        }
        color
    };
    let (background, foreground) = (read("background", colors.get("background")), read("foreground", colors.get("foreground")));
    let (Some(background), Some(foreground)) = (background, foreground) else {
        return Some(Err(match lost.len() {
            0 => "A Ghostty theme needs a background and a foreground.".into(),
            count => format!("A Ghostty theme's colors are read as hex, such as #1d1f21, and its {} {} not.", lost.join(" and "), if count == 1 { "is" } else { "are" }),
        }));
    };
    let dark = light_of(background) < 0.5;
    let mut palette = greys(background, foreground, dark);
    // A terminal draws its selection with a text color of its own; here the text stays as it is, so the color is a wash.
    if let Some(selection) = read("selection-background", colors.get("selection-background")) {
        palette.insert("selection.background".into(), format!("{}66", hex(selection)));
    }
    for (token, index) in ANSI {
        if let Some(color) = read(&format!("palette {index}"), numbered.get(&index)) {
            palette.insert(token.into(), hex(color));
        }
    }
    if !lost.is_empty() {
        notes.push(format!("Left out colors that are not written as hex: {}.", lost.join(", ")));
    }
    let contrast = super::legible::ratio(light_of(background), light_of(foreground));
    if contrast < super::legible::TEXT {
        notes.push(format!("Its text has a contrast of {contrast:.1}:1 on its background, under the 4.5:1 of WCAG AA. Agent paints the text darker or lighter until it can be read."));
    }
    let mut draft = Draft { name: Some(stem.unwrap_or("Ghostty theme").into()), ..Draft::default() };
    draft.theme.set_palette(if dark { Mode::Dark } else { Mode::Light }, palette);
    Some(Ok(draft))
}

/// The name of a file without its folder and its last extension, as the name of a theme that brings none.
fn stem_of(file: &str) -> Option<&str> {
    let base = file.rsplit(['/', '\\']).next()?.trim();
    let stem = match base.rfind('.') {
        Some(dot) if dot > 0 => base[..dot].trim(),
        _ => base,
    };
    (!stem.is_empty()).then_some(stem)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    pub theme: Theme,
    /// What was left out or is different here.
    pub notes: Vec<String>,
}

/// A theme file as text (Agent, T3 Code or VS Code as JSON, or a Ghostty theme) to the theme it holds. `file` names a
/// theme whose text does not: a Ghostty theme never does.
pub fn parse_import(text: &str, existing: &[Theme], file: Option<&str>) -> Result<Import, String> {
    if text.encode_utf16().count() > LIMIT_FILE {
        return Err("The file is larger than 512 KiB.".into());
    }
    if text.trim().is_empty() {
        return Err("There is nothing to import: the text is empty.".into());
    }
    let stem = file.and_then(stem_of);
    let mut notes = Vec::new();
    // A name the file gave is the author's; one made from the file's own name, or from a marketplace title, is not.
    let mut source = None;
    let draft = match parse_jsonc(text) {
        // What opens as JSON was meant as JSON; anything else is read as the lines of a Ghostty theme.
        Err(_) if text.trim_start_matches(|letter: char| letter.is_whitespace() || letter == '\u{feff}').starts_with(['[', '{']) => {
            return Err("This is not valid JSON.".into());
        }
        Err(_) => {
            source = Some("ghostty");
            from_ghostty(text, &mut notes, stem).ok_or("This is neither a theme as JSON nor a Ghostty theme with a background and a foreground.")??
        }
        Ok(file) => {
            let Some(fields) = file.as_object() else { return Err("A theme file holds one JSON object.".into()) };
            let editor = |colors: &Map<String, Value>| colors.keys().any(|key| key.contains('.') && key != "sidebar.background");
            if fields.get("mode").is_some_and(Value::is_string) {
                from_kit(&file, &mut notes)?
            } else if fields.contains_key("appearance") {
                from_t3(&file, &mut notes)?
            } else if fields.get("type").is_some_and(Value::is_string) || fields.contains_key("tokenColors") || fields.get("colors").and_then(Value::as_object).is_some_and(editor) {
                source = Some("vscode");
                from_vscode(&file, &mut notes, stem)?
            } else {
                return Err("This is not a theme file: it has no \"mode\", \"appearance\" or \"type\".".into());
            }
        }
    };

    let mut name = draft.name.as_ref().and_then(Value::as_str).unwrap_or_default().trim().to_string();
    if source.is_some() && name.encode_utf16().count() > LIMIT_NAME {
        name = cut(&name, LIMIT_NAME).trim().into();
        notes.push("The name was shortened to 48 characters.".into());
    }
    if !is_name(&name) {
        return Err(if name.is_empty() { "The theme needs a name." } else { "The theme name is longer than 48 characters." }.into());
    }
    if !draft.theme.has_colors() {
        return Err("No usable colors: every color must be a literal such as #1a2b3c or oklch(0.6 0.2 280).".into());
    }
    let hint = match &draft.id {
        None => None,
        Some(id) => Some(id.as_str().filter(|id| is_id(id, LIMIT_NAME)).ok_or("A theme id has lowercase letters, numbers and hyphens, up to 48.")?),
    };
    let mut id = hint.map_or_else(|| id_from_name(&name), str::to_string);
    if is_reserved(&id) {
        match source {
            Some(source) if hint.is_none() => id = cut(&format!("{id}-{source}"), LIMIT_NAME),
            _ => return Err(format!("The theme id \"{id}\" is reserved for a built-in theme or a setting.")),
        }
    }
    if draft.left_out > 0 {
        notes.push(format!("CSS: {} left out as unsafe or unsupported.", css::items(draft.left_out)));
    }
    let (id, name) = fresh_identity(&name, existing, Some(&id));
    Ok(Import { theme: Theme { id, name, ..draft.theme }, notes })
}

/// A theme published for this computer (`themes.rs`), in Agent's own format or T3 Code's. Its id is its file's name;
/// None for what this window cannot show.
pub fn read_published(id: &str, text: &str, background: Option<&str>) -> Option<Theme> {
    if !is_id(id, LIMIT_NAME) || is_reserved(id) {
        return None;
    }
    let file: Value = serde_json::from_str(text).ok()?;
    file.as_object()?;
    let mut notes = Vec::new();
    let draft = if file.get("mode").is_some_and(Value::is_string) { from_kit(&file, &mut notes) } else { from_t3(&file, &mut notes) }.ok()?;
    let name = draft.name.as_ref()?.as_str().filter(|name| is_name(name))?.trim();
    let background = background.filter(|background| !background.is_empty()).map(str::to_string);
    draft.theme.has_colors().then(|| Theme { id: id.into(), name: name.into(), published: true, background, ..draft.theme.clone() })
}

/// The theme as a file `parse_import` reads back as the same theme.
pub fn export(theme: &Theme) -> String {
    let mode = if theme.dark.is_some() { Mode::Dark } else { Mode::Light };
    let mut file = json!({ "format": "agent-theme", "version": 1, "id": theme.id, "name": theme.name, "mode": mode, "colors": theme.palette(mode).cloned().unwrap_or_default() });
    if let Some(other) = theme.palette(mode.other()) {
        file["variants"] = json!({ mode.other().name(): other });
    }
    if let Some(css) = &theme.css {
        file["css"] = json!(css);
    }
    if let Some(syntax) = &theme.syntax {
        file["syntax"] = json!(syntax);
    }
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_fetch_or_refer_is_refused() {
        let long = "x".repeat(300);
        for color in [
            "",
            "url(https://evil.test/x.png)",
            "var(--background)",
            "#12",
            "#gggggg",
            "red; background: blue",
            "rgb(1 2 3) !important",
            "calc(1px)",
            "color-mix(in oklab, url(x), white)",
            "color-mix(in oklab, var(--x), white)",
            "expression(1)",
            "rgb(1 2 3)}",
            "\\75rl(x)",
            long.as_str(),
            "currentcolor",
            "currentColor",
            "color-mix(in oklab, currentcolor, white)",
            "color-mix(in srgb, #000 0%, currentColor)",
            "rgb(from currentcolor r g b)",
            "oklch(from currentColor l c h / 50%)",
            "rgb(from canvastext r g b)",
            "hsl(from red h s l)",
            "color-mix(in srgb, rgb(from canvas r g b), white)",
            "canvas",
            "canvastext",
            "AccentColor",
        ] {
            assert!(!is_color(color), "{color}");
        }
    }
}
