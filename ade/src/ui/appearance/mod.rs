//! Appearance, colors and typography: the settings behind the page of that name, written to `look::Choice`
//! (`appearance.ts`, `appearance-apply.ts`, `appearance-published.ts`).
//!
//! `install` before the first window, so its first frame is already the user's; `follow` once the host runs. A view
//! reads what is no part of `look` with `appearance(cx)`: the width of a page an agent wrote, whether the composer
//! keeps its branch and worktree controls in a started thread, the mark of a thread's machine and which parts of the
//! terminal's look were chosen here.

pub mod backdrop;
mod cards;
mod controls;
mod css;
mod dialogs;
mod editor;
pub mod icon_drawing;
mod icon_picker;
pub mod icons;
mod legible;
mod model;
mod open_vsx;
mod page;
#[cfg(test)]
mod page_tests;
mod pictures;
pub mod scenes;
mod store;
mod themes;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::Duration;

use ade_core::store::Store as Host;
use gpui_kit::{App, AppContext as _, Entity, Global, KeyBinding, SharedString, actions};

use self::icons::Tone;
pub use self::model::{ChatWidth, Effective, Env, PreviewWidth, Scheme, Settings, TerminalChoices};
pub use self::page::settings_page;
use self::store::{Outcome, Store};
use self::themes::{Mode, Theme};
use crate::look::{self, Choice, color, look};
use crate::ui::nav::{Go, Page, go};
use crate::{a11y, host, storage};

actions!(appearance, [CycleScheme, ChooseTheme]);

pub struct Appearance {
    store: Store,
    /// The settings as shown: the saved ones under a preview.
    pub shown: Settings,
    pub effective: Effective,
    /// Colors of the theme in use were changed so that its text can be read.
    corrected: bool,
    /// What was read or written last, to tell a change made elsewhere from one of its own.
    kept: Option<String>,
}

impl Global for Appearance {}

/// The families this device has, in lower case. None were asked for yet.
#[derive(Default)]
struct Fonts(Option<BTreeSet<String>>);

impl Global for Fonts {}

pub fn appearance(cx: &App) -> &Appearance {
    cx.global::<Appearance>()
}

impl Appearance {
    /// The app icon the user chose; a preview is not it.
    pub fn app_icon(&self) -> icons::Icon {
        self.store.settings().app_icon
    }

    /// Which of the terminal's font, size and colors the user chose here, over those of their Ghostty config.
    pub fn terminal_choices(&self) -> TerminalChoices {
        model::terminal_choices(&self.shown, &self.effective)
    }
}

/// Reads the saved appearance; the first window opens with `choice`.
pub fn install(cx: &mut App) {
    let store = Store::new(|key| storage::get(key, cx));
    let env = env(cx);
    let shown = store.shown();
    let effective = model::resolve(&shown, env);
    let kept = storage::get(model::STORAGE_KEY, cx);
    weigh(&shown, cx);
    cx.set_global(Appearance { store, shown, effective, corrected: false, kept });
    let stored = storage::storage(cx);
    cx.subscribe(&stored, |_, storage::Changed(key), cx| {
        if key == model::STORAGE_KEY {
            reread(cx);
        }
    })
    .detach();
    let families = cx.text_system().all_font_names();
    cx.set_global(Fonts(Some(families.into_iter().map(|name| name.to_lowercase()).collect())));
    let corrected = !corrected(cx).is_empty();
    cx.global_mut::<Appearance>().corrected = corrected;
    let keys = if cfg!(target_os = "macos") { ["cmd-alt-shift-a", "cmd-alt-a"] } else { ["ctrl-alt-shift-a", "ctrl-alt-a"] };
    // Without a context: both work from any field.
    cx.bind_keys([KeyBinding::new(keys[0], CycleScheme, None), KeyBinding::new(keys[1], ChooseTheme, None)]);
    cx.on_action(|_: &CycleScheme, cx| {
        let _ = change(cx, |store| {
            store.update(|settings| {
                settings.scheme = match settings.scheme {
                    Scheme::System => Scheme::Light,
                    Scheme::Light => Scheme::Dark,
                    Scheme::Dark => Scheme::System,
                }
            })
        });
    });
    cx.on_action(|_: &ChooseTheme, cx| {
        let Appearance { store, effective, .. } = appearance(cx);
        if !store.css(effective.mode).is_empty() {
            let env = self::env(cx);
            drop(change(cx, |store| store.rescue(env)));
            return;
        }
        // While Agent is not in front no window is the active one; the key still came to one of them.
        let Some(window) = cx.active_window().or_else(|| cx.windows().into_iter().next()) else { return };
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| go(Go::Page(Page::Settings(Some("Appearance".into()))), window, cx));
        });
    });
}

/// Whether this device has `family`. Where the system lists none, as in a test, each is taken to be there.
fn has_font(family: &str, cx: &App) -> bool {
    let known = cx.try_global::<Fonts>().and_then(|fonts| fonts.0.as_ref()).filter(|fonts| !fonts.is_empty());
    model::is_generic(family) || known.is_none_or(|fonts| fonts.contains(&family.to_lowercase()))
}

/// The families of a list that can be drawn with. The engine passes over none that is missing, and has no name for a
/// generic one: that is the system's font of its kind, or the one the app ships with.
fn drawn(list: &str, cx: &App) -> Vec<String> {
    let system = |name: String| match name.as_str() {
        "serif" | "ui-serif" => Some(
            if cfg!(target_os = "macos") {
                "Times"
            } else if cfg!(windows) {
                "Times New Roman"
            } else {
                "DejaVu Serif"
            }
            .to_string(),
        ),
        "monospace" | "ui-monospace" => Some(
            if cfg!(target_os = "macos") {
                "Menlo"
            } else if cfg!(windows) {
                "Consolas"
            } else {
                "DejaVu Sans Mono"
            }
            .to_string(),
        ),
        name if model::is_generic(name) => None,
        _ => has_font(&name, cx).then_some(name),
    };
    model::families(list).into_iter().filter_map(system).collect()
}

/// The colors of the theme in use that were changed because text could not be read in them, or on them.
fn corrected(cx: &App) -> BTreeMap<String, String> {
    let Appearance { store, shown, effective, .. } = appearance(cx);
    let theme = store.find(&effective.theme).cloned().unwrap_or_default();
    let css = css_of(store, shown, effective, effective.mode).variables;
    let accent = Accent::of(shown, cx);
    corrections(&theme, &palette_of(&theme, effective.mode, &accent), &accent.over(&css), effective.mode, &accent)
}

/// The accent there is to paint with: what `ACCENT` and `--system-accent` say, and the color the user chose for it.
struct Accent {
    text: String,
    chosen: Option<Tone>,
}

impl Accent {
    fn of(shown: &Settings, cx: &App) -> Accent {
        Accent { text: shown.accent.map_or_else(|| look::system_accent_text(cx), |tone| tone.colors()[1].into()), chosen: shown.accent }
    }

    /// The color, and black or white for what is written on it.
    fn colors(&self) -> Option<[String; 2]> {
        let color = self.chosen?.colors()[1];
        Some([color.into(), legible::label_on(color::parse(color, &|_| None)?)])
    }

    /// The variables of a theme's CSS that stay: a chosen accent wins over the theme's.
    fn over(&self, css: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut css = css.clone();
        if self.chosen.is_some() {
            css.retain(|name, _| !matches!(name.as_str(), "--accent" | "--accent-foreground"));
        }
        css
    }
}

/// The attributes the web page had on its root, by which a theme's CSS can tell how it is drawn.
fn attributes(shown: &Settings, effective: &Effective, mode: Mode) -> BTreeMap<&'static str, String> {
    let name = |value: serde_json::Value| value.as_str().unwrap_or_default().to_string();
    BTreeMap::from([
        ("data-theme", mode.name().to_string()),
        ("data-high-contrast", effective.high_contrast.to_string()),
        ("data-reduced-motion", effective.reduced_motion.to_string()),
        ("data-glass", (shown.glass < 100).to_string()),
        ("data-chat-width", name(serde_json::json!(shown.chat_width))),
        ("data-shared-panel-width", shown.shared_panel_width.to_string()),
        ("data-env-identification", name(serde_json::json!(shown.environment_identification))),
    ])
}

/// What the CSS of the theme for `mode` says of the root, once custom CSS is allowed.
fn css_of(store: &Store, shown: &Settings, effective: &Effective, mode: Mode) -> css::Applied {
    css::applied(store.css(mode), &page_of(shown, effective, mode))
}

fn page_of(shown: &Settings, effective: &Effective, mode: Mode) -> css::Page {
    css::Page { dark: mode == Mode::Dark, more_contrast: effective.high_contrast, reduced_motion: effective.reduced_motion, attributes: attributes(shown, effective, mode) }
}

/// What `css` gives the elements of the interface, over the variables `over` of the theme in use.
fn dressed(css: &css::Applied, over: &BTreeMap<String, String>, mode: Mode, accent: &str, cx: &App) -> css::elements::Dressed {
    let (picture, radii) = (pictures::width(cx).is_some(), radii_of(&css.variables));
    let variable = |name: &str| {
        let own = || css.variables.get(name).filter(|_| !over.contains_key(name)).cloned();
        let radius = || look::radius::VARIABLES.iter().zip(radii).find(|((known, _), _)| *known == name).map(|(_, px)| format!("{px}px"));
        css::elements::theme_picture(picture, name).or_else(own).or_else(radius).or_else(|| look::variable(mode == Mode::Dark, over, accent, name))
    };
    css::elements::dress(&css.elements, &variable, &|list| letters(list, cx))
}

/// The families of a list that can be drawn with and read.
fn letters(list: &str, cx: &App) -> Vec<String> {
    drawn(list, cx).into_iter().filter(|family| !PICTURES.iter().any(|word| family.to_lowercase().contains(word))).collect()
}

/// Words that name a font of pictures. A question in one could not be read.
const PICTURES: [&str; 7] = ["dings", "dingbat", "symbol", "ornament", "emoji", "barcode", "marlett"];

/// The corners a theme's CSS sets. Those of the kit follow `--radius`, unless they are set themselves.
fn radii_of(variables: &BTreeMap<String, String>) -> [f32; 8] {
    let read = |name: &str| css::length(variables.get(name)?, variables);
    let base = read("--radius");
    let mut radii = look::radius::DEFAULT;
    for (radius, (name, share)) in radii.iter_mut().zip(look::radius::VARIABLES) {
        *radius = read(name).or_else(|| Some(base? * share?)).unwrap_or(*radius);
    }
    radii
}

fn env(cx: &App) -> Env {
    let more_contrast = a11y::more_contrast();
    #[cfg(feature = "driver")]
    let more_contrast = cx.try_global::<look::Emulated>().and_then(|system| system.more_contrast).unwrap_or(more_contrast);
    Env { dark: look::system_dark(cx), reduced_motion: cx.reduce_motion(), more_contrast }
}

/// What the end to end tests ask the appearance for, by the attributes and variables the page had on its root element.
#[cfg(feature = "driver")]
pub fn told(cx: &App) -> (BTreeMap<&'static str, String>, BTreeMap<String, String>) {
    let (Appearance { store, shown, effective, .. }, look) = (appearance(cx), look(cx));
    let (choice, mut marks) = (&look.choice, attributes(shown, effective, if look.dark { Mode::Dark } else { Mode::Light }));
    if store.previewing() {
        marks.insert("data-appearance-preview", "true".into());
    }
    let corrected = corrected(cx);
    if !corrected.is_empty() {
        marks.insert("data-appearance-legibility", corrected.into_keys().collect::<Vec<_>>().join(" "));
    }
    let mut variables = look::painted(cx);
    // What the accent comes to: `computed --accent-ink`.
    let accents = ["--accent", "--accent-foreground", "--accent-ink", "--focus-outline", "--selection", "--system-accent", "--window-primary"];
    let computed = accents.map(|name| (format!("computed {name}"), color::hex(color::parse(&format!("var({name})"), &|name| variables.get(name).cloned()).unwrap_or_default())));
    variables.extend(computed);
    let families = |font: &gpui_kit::Font| std::iter::once(font.family.to_string()).chain(font.fallbacks.iter().flat_map(|more| more.fallback_list().to_vec())).collect::<Vec<_>>().join(", ");
    variables.extend(
        [
            ("font-size", format!("{}px", choice.interface_size)),
            ("--appearance-font-size-ui", format!("{}px", choice.interface_size)),
            ("--appearance-font-size-prompt", format!("{}px", choice.prompt_size)),
            ("--appearance-font-size-code", format!("{}px", choice.code_size)),
            ("--appearance-font-size-terminal", format!("{}px", choice.terminal_size)),
            ("--appearance-font-sans", families(&look.sans)),
            ("--appearance-font-code", families(&look.mono)),
            ("--appearance-font-composer", families(&look.composer)),
            ("--appearance-font-terminal", families(&look.terminal)),
            ("--appearance-panel-duration", format!("{}ms", choice.panel_animation.as_millis())),
            ("--appearance-glass", format!("{}%", (choice.glass * 100.).round())),
        ]
        .map(|(name, value)| (name.to_string(), value)),
    );
    if !store.css(if look.dark { Mode::Dark } else { Mode::Light }).is_empty() {
        variables.insert("--appearance-custom-css".into(), if look::elements::paused(cx) { "paused" } else { "on" }.into());
    }
    variables.extend(pictures::width(cx).map(|width| (css::elements::THEME_VARIABLE.to_string(), format!("{width}px wide"))));
    variables.extend(look::radius::VARIABLES.iter().zip(choice.radii).map(|((name, _), px)| (name.to_string(), format!("{px}px"))));
    (marks, variables)
}

/// What the windows are painted with. Its colors stand on the system's accent, which `refresh` hears of later.
pub fn choice(cx: &App) -> Choice {
    let Appearance { store, shown, effective, .. } = appearance(cx);
    let accent = Accent::of(shown, cx);
    let code = |mode| store.visible(shown.theme(mode)).and_then(|theme| theme.syntax(mode).cloned()).unwrap_or_default();
    let own = |list: &str| if shown.separate_fonts { drawn(list, cx) } else { Vec::new() };
    let css = css_of(store, shown, effective, effective.mode);
    let family = css.font_family.as_deref().map(|list| letters(list, cx));
    let (least, most) = model::SIZE_INTERFACE;
    let [light, darks] = [Mode::Light, Mode::Dark].map(|mode| written_over(store, shown, effective, mode, &accent));
    let elements = dressed(&css, if effective.mode == Mode::Dark { &darks } else { &light }, effective.mode, &accent.text, cx).elements;
    Choice {
        dark: match shown.scheme {
            Scheme::System => None,
            Scheme::Light => Some(false),
            Scheme::Dark => Some(true),
        },
        accent: accent.chosen.is_some().then_some(accent.text),
        light,
        darks,
        code_light: code(Mode::Light),
        code_dark: code(Mode::Dark),
        sans: family.filter(|families| !families.is_empty()).unwrap_or_else(|| drawn(&shown.font_family_sans, cx)),
        mono: drawn(&shown.font_family_code, cx),
        composer: own(&shown.font_family_composer),
        terminal: own(&shown.font_family_terminal),
        interface_size: css.font_size.map_or(shown.font_size_interface.into(), |size| size.clamp(least.into(), most.into())),
        prompt_size: shown.prompt_size(),
        code_size: shown.font_size_code.into(),
        terminal_size: shown.terminal_size(),
        glass: f32::from(shown.glass) / 100.,
        panel_animation: Duration::from_millis(effective.panel_animation_ms.into()),
        reduced_motion: effective.reduced_motion,
        high_contrast: effective.high_contrast,
        chat_width: match shown.chat_width {
            ChatWidth::Comfortable => look::ChatWidth::Comfortable,
            ChatWidth::Wide => look::ChatWidth::Wide,
            ChatWidth::Full => look::ChatWidth::Full,
        },
        html_preview_width: match shown.html_preview_width {
            PreviewWidth::Chat => look::ChatWidth::Comfortable,
            PreviewWidth::Wide => look::ChatWidth::Wide,
            PreviewWidth::Full => look::ChatWidth::Full,
        },
        shared_panel_width: shown.shared_panel_width,
        radii: radii_of(&css.variables),
        elements,
    }
}

/// Reads the pictures the theme in use and its CSS put behind elements.
fn show_pictures(cx: &mut App) {
    let Appearance { store, shown, effective, .. } = appearance(cx);
    let theme = store.find(&effective.theme).and_then(|theme| Some((theme.id.clone(), theme.background.clone()?)));
    let css = css_of(store, shown, effective, effective.mode);
    let accent = Accent::of(shown, cx);
    let carried = if css.elements.is_empty() { BTreeMap::new() } else { dressed(&css, &written_over(store, shown, effective, effective.mode, &accent), effective.mode, &accent.text, cx).pictures };
    pictures::of_theme(theme, cx);
    pictures::of_css(carried, cx);
}

/// The variables the theme for `mode`, its CSS and the contrast write over the sheet's.
fn written_over(store: &Store, shown: &Settings, effective: &Effective, mode: Mode, accent: &Accent) -> BTreeMap<String, String> {
    let theme = store.visible(shown.theme(mode)).unwrap_or_else(|| themes::builtins()[0].clone());
    let mut over = colors_of(&theme, mode, &css_of(store, shown, effective, mode).variables, accent);
    let sheet = |over: &BTreeMap<String, String>, name: &str| look::variable(mode == Mode::Dark, over, &accent.text, name);
    let moved = model::contrast_overrides(effective.contrast, |name| sheet(&over, name));
    over.extend(moved.into_iter().map(|(name, value)| (name.to_string(), value)));
    if let Some(colors) = accent.colors() {
        over.extend(["--window-primary", "--window-primary-foreground"].map(String::from).into_iter().zip(colors));
    }
    over
}

/// The variables `theme` sets for `mode`, with those of its CSS, `css`, over its palette. A palette that is not the
/// app's own is measured, and what would leave text that cannot be read on what it is written on is changed until it
/// can: no theme blanks an approval.
fn colors_of(theme: &Theme, mode: Mode, css: &BTreeMap<String, String>, accent: &Accent) -> BTreeMap<String, String> {
    let (mut over, css) = (palette_of(theme, mode, accent), accent.over(css));
    let corrected = corrections(theme, &over, &css, mode, accent);
    over.extend(css_colors(&over, &css, mode, &accent.text));
    over.extend(corrected);
    over
}

fn palette_of(theme: &Theme, mode: Mode, accent: &Accent) -> BTreeMap<String, String> {
    let mut palette = theme.palette(mode).cloned().unwrap_or_default();
    if let Some([color, label]) = accent.colors() {
        palette.insert("primary.background".into(), color);
        palette.insert("primary.foreground".into(), label);
        // Without the theme's own, the app makes these two from the accent.
        palette.remove("ring");
        palette.remove("selection.background");
    }
    themes::TOKENS
        .iter()
        .filter_map(|(token, variable, _)| Some((variable.to_string(), palette.get(*token)?.clone())))
        // One that no engine reads is as if it were not there.
        .filter(|(_, value)| color::parse(&value.replace("ACCENT", &accent.text), &|_| None).is_some())
        .collect()
}

/// The colors among the variables of a theme's CSS, over the palette it stands on.
fn css_colors(palette: &BTreeMap<String, String>, css: &BTreeMap<String, String>, mode: Mode, accent: &str) -> BTreeMap<String, String> {
    css::colors(css, &|name| look::variable(mode == Mode::Dark, palette, accent, name))
}

/// What is written over the palette and the CSS of a theme that is not the app's own.
fn corrections(theme: &Theme, palette: &BTreeMap<String, String>, css: &BTreeMap<String, String>, mode: Mode, accent: &Accent) -> BTreeMap<String, String> {
    if theme.builtin {
        return BTreeMap::new();
    }
    let mut over = palette.clone();
    let text = &accent.text;
    over.extend(css_colors(palette, css, mode, text));
    // A theme names its accent with a color of its own: `ACCENT` is the system's.
    let named = if accent.chosen.is_some() { theme.palette(mode).and_then(|palette| palette.get("primary.background")) } else { over.get("--accent") };
    let own_accent = named.is_some_and(|color| !color.contains("ACCENT"));
    let read = |over: &BTreeMap<String, String>, name: &str| {
        let color = color::parse(&look::variable(mode == Mode::Dark, over, text, name)?, &|name| look::variable(mode == Mode::Dark, over, text, name))?;
        // As a screen shows it: eight bits a channel.
        Some(color.map(|channel| (f64::from(channel) * 255.).round() / 255.))
    };
    let mut out = legible::overrides(|name| read(&over, name), own_accent);
    if !css.is_empty() {
        over.extend(out.clone());
        out.extend(legible::stray_overrides(|name| read(&over, name), |name| css.contains_key(name)));
    }
    out
}

/// Paints every window as the store and the system are now.
pub fn refresh(cx: &mut App) {
    let env = env(cx);
    let appearance = cx.global_mut::<Appearance>();
    appearance.shown = appearance.store.shown();
    appearance.effective = model::resolve(&appearance.shown, env);
    weigh(&appearance.shown.clone(), cx);
    let corrected = !corrected(cx).is_empty();
    cx.global_mut::<Appearance>().corrected = corrected;
    show_pictures(cx);
    if look::is_installed(cx) {
        let choice = choice(cx);
        if look(cx).choice != choice {
            look::choose(choice, cx);
        }
    }
    cx.refresh_windows();
}

/// Font smoothing is the web's `-webkit-font-smoothing: antialiased`: glyphs keep their weight. Without it macOS
/// thickens them.
fn weigh(shown: &Settings, cx: &App) {
    cx.text_system().set_thickens_glyphs(!shown.font_smoothing);
}

/// Takes over what something else wrote as the appearance.
fn reread(cx: &mut App) {
    let kept = storage::get(model::STORAGE_KEY, cx);
    if appearance(cx).kept != kept {
        let store = Store::new(|key| storage::get(key, cx));
        let appearance = cx.global_mut::<Appearance>();
        (appearance.store, appearance.kept) = (store, kept);
        refresh(cx);
    }
}

/// Changes the store, writes what it is to keep, and paints.
fn change<T>(cx: &mut App, change: impl FnOnce(&mut Store) -> T) -> T {
    let store = &mut cx.global_mut::<Appearance>().store;
    let answer = change(store);
    for (key, value) in store.writes() {
        if key == model::STORAGE_KEY {
            cx.global_mut::<Appearance>().kept = Some(value.clone());
        }
        storage::set(key, value, cx);
    }
    refresh(cx);
    answer
}

/// Changes a setting for good.
pub fn set(cx: &mut App, update: impl FnOnce(&mut Settings)) -> Outcome {
    change(cx, |store| store.update(update))
}

/// The themes to choose from: the id, the name, and whether it is the dark or the light half of it.
pub fn choices(cx: &App) -> Vec<(SharedString, SharedString, bool)> {
    let known = cx.try_global::<Appearance>().map(|appearance| appearance.store.known()).unwrap_or_default();
    let halves = |theme: &Theme| Mode::ALL.map(|mode| theme.supports(mode).then(|| (theme.id.clone().into(), theme.name.clone().into(), mode == Mode::Dark)));
    known.iter().flat_map(halves).flatten().collect()
}

/// Shows the half of a theme from now on.
pub fn choose(id: &str, dark: bool, cx: &mut App) {
    // What could not be saved is said on the page of the appearance.
    let _ = set(cx, |settings| settings.set_theme(if dark { Mode::Dark } else { Mode::Light }, id));
}

/// Shows a change without keeping it; None goes back to what is kept. Nothing is painted for the same change again.
fn preview(cx: &mut App, change: Option<impl FnOnce(&mut Settings)>) {
    if cx.global_mut::<Appearance>().store.preview(change) {
        refresh(cx);
    }
}

/// Hears of the themes published for this computer, and of the system's accent and appearance.
pub fn follow(cx: &mut App) {
    cx.observe_global::<look::Look>(|cx| {
        let env = env(cx);
        let Appearance { shown, effective, .. } = appearance(cx);
        // The colors measured stand on the accent, and `look` has just learnt another one.
        if model::resolve(shown, env) != *effective || look(cx).choice != choice(cx) {
            cx.defer(refresh);
        }
    })
    .detach();
    let watch: Entity<()> = cx.new(|cx| {
        host::on("themes-changed", cx, |(), _: serde_json::Value, cx| read_published(cx)).detach();
    });
    cx.set_global(Watch(watch));
    read_published(cx);
}

/// Hears `themes-changed` for as long as the app runs.
struct Watch(#[expect(dead_code, reason = "held for its subscription")] Entity<()>);

impl Global for Watch {}

fn read_published(cx: &mut App) {
    let app = host::app(cx);
    let read = cx.background_spawn(async move { ade_host::themes::themes(app.state::<Mutex<Host>>()) });
    cx.spawn(async move |cx| match read.await {
        Ok(read) => cx.update(|cx| change(cx, |store| store.set_published(read.themes, &read.selection, read.skipped))),
        Err(error) => eprintln!("ade: the themes published for this computer cannot be read: {error}"),
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blue() -> Accent {
        Accent { text: "#3584e4".into(), chosen: None }
    }

    #[test]
    fn a_chosen_accent_goes_over_the_theme_s_and_the_system_s() {
        let theme = themes::parse_import(r##"{"name":"Own","mode":"light","colors":{"background":"#fff","primary":"#123456","ring":"#abcdef"}}"##, &[], None).unwrap().theme;
        let css = BTreeMap::from([("--accent".to_string(), "#777".to_string()), ("--surface".to_string(), "#eee".to_string())]);
        for (tone, label) in [(Tone::Yellow, "#000000"), (Tone::Violet, "#ffffff")] {
            let accent = Accent { text: tone.colors()[1].into(), chosen: Some(tone) };
            for theme in [&theme, &themes::builtins()[0]] {
                let over = colors_of(theme, Mode::Light, &css, &accent);
                assert_eq!((&*over["--accent"], &*over["--accent-foreground"], over.get("--focus-outline")), (tone.colors()[1], label, None));
                let read = |name: &str| color::hex(color::parse(&format!("var({name})"), &|name| look::variable(false, &over, &accent.text, name)).unwrap());
                assert_eq!(read("--control-on"), format!("{}ff", tone.colors()[1]));
                assert_eq!(&read("--selection")[..7], tone.colors()[1]);
                assert_eq!(read("--surface"), "#eeeeeeff");
            }
        }
        let mut store = Store::new(|_| None);
        store.update(|settings| settings.accent = Some(Tone::Pink)).unwrap();
        let (shown, accent) = (store.shown(), Accent { text: Tone::Pink.colors()[1].into(), chosen: Some(Tone::Pink) });
        let over = written_over(&store, &shown, &model::resolve(&shown, Env::default()), Mode::Light, &accent);
        assert_eq!((&*over["--window-primary"], &*over["--window-primary-foreground"]), ("#ff2484", "#000000"));
    }

    #[test]
    fn a_stranger_s_palette_is_measured_and_the_app_s_own_is_not() {
        let blank = themes::parse_import(r##"{"name":"Blank","mode":"dark","colors":{"background":"#000","foreground":"#000","ring":"rgb(foo)"}}"##, &[], None).unwrap().theme;
        let over = colors_of(&blank, Mode::Dark, &BTreeMap::new(), &blue());
        assert_eq!(over["--background"], "#000");
        assert_ne!(over["--foreground"], "#000");
        assert!(!over.contains_key("--focus-outline"));
        for theme in themes::builtins() {
            for mode in Mode::ALL {
                assert_eq!(colors_of(theme, mode, &BTreeMap::new(), &blue()).len(), theme.palette(mode).unwrap().len());
                // And would pass if it were.
                let measured = colors_of(&Theme { builtin: false, ..theme.clone() }, mode, &BTreeMap::new(), &blue());
                let changed: Vec<_> =
                    measured.iter().filter(|(name, value)| themes::TOKENS.iter().any(|(token, variable, _)| variable == name && theme.palette(mode).unwrap().get(*token) != Some(value))).collect();
                assert!(changed.iter().all(|(name, _)| *name == "--accent-foreground"), "{} {mode:?}: {changed:?}", theme.id);
            }
        }
    }

    #[test]
    fn contrast_moves_the_theme_s_own_colors() {
        let mut store = Store::new(|_| None);
        store.update(|settings| (settings.contrast, settings.dark_theme) = (150, "ocean".into())).unwrap();
        let shown = store.shown();
        let over = written_over(&store, &shown, &model::resolve(&shown, Env::default()), Mode::Dark, &blue());
        assert_eq!(over["--text-muted"], "color-mix(in oklab, oklch(0.74 0.02 235) 50%, var(--foreground))");
        assert_eq!(over["--border"], "color-mix(in oklab, oklch(0.32 0.03 235) 87.5%, var(--foreground))");
    }

    #[test]
    fn the_variables_of_a_theme_s_css_go_over_its_palette_and_stay_readable() {
        let theme = themes::parse_import(r##"{"name":"Styled","mode":"dark","colors":{"background":"#101018","foreground":"#e8e8f0"}}"##, &[], None).unwrap().theme;
        let page = css::Page { dark: true, attributes: [("data-theme", "dark".to_string())].into(), ..css::Page::default() };
        let colors = |text: &str| colors_of(&theme, Mode::Dark, &css::applied(text, &page).variables, &blue());
        let over = colors(":root{--mine:#203040;--surface:var(--mine);--border:color-mix(in srgb, var(--foreground) 50%, transparent);--gap:2px}");
        assert_eq!((over["--surface"].as_str(), over["--border"].as_str(), over["--background"].as_str()), ("#203040ff", "#e8e8f080", "#101018"));
        assert!(!over.contains_key("--gap"));
        // Whatever it sets, text is read on what it is written on.
        for text in [
            "*{--foreground:#101018!important}",
            ":root{--foreground:transparent;--text-secondary:transparent;--text-muted:var(--background);--danger:var(--background)}",
            ":root{--surface:#e8e8f0;--surface-raised:#e8e8f0;--surface-pressed:#e8e8f0;--control-surface:#e8e8f0;--details-surface:#fff}",
            ":root{--warning:#101018;--success:#111;--control-on:#777;--control-glyph:#777;--accent:#fff;--accent-foreground:#fff}",
        ] {
            let over = colors(text);
            let read = |name: &str| color::parse(&format!("var({name})"), &|name| look::variable(true, &over, "#3584e4", name)).unwrap();
            let light = |color: color::Color| legible::luminance([color[0], color[1], color[2]].map(f64::from));
            for ground in ["--background", "--surface", "--surface-raised", "--surface-muted", "--details-surface"] {
                for ink in ["--foreground", "--text-secondary", "--text-muted", "--danger", "--warning", "--success"] {
                    assert_eq!(read(ink)[3], 1., "{text}: {ink}");
                    assert!(legible::ratio(light(read(ink)), light(read(ground))) >= 2.9, "{text}: {ink} on {ground}");
                }
            }
            for (label, face) in [("--accent-foreground", "--accent"), ("--control-glyph", "--control-on")] {
                assert!(legible::ratio(light(read(label)), light(read(face))) >= 2.9, "{text}: {label} on {face}");
            }
        }
    }

    #[test]
    fn a_theme_s_css_sets_the_corners() {
        let radii = |pairs: &[(&str, &str)]| radii_of(&pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect());
        assert_eq!(radii(&[]), look::radius::DEFAULT);
        assert_eq!(radii(&[("--radius-md", "2px"), ("--radius", "10px"), ("--radius-panel", "var(--radius-md)")]), [4., 2., 8., 12., 16., 18., 2., 26.]);
    }
}
