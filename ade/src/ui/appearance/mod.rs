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
mod dialogs;
mod editor;
mod legible;
mod model;
mod open_vsx;
mod page;
#[cfg(test)]
mod page_tests;
pub mod scenes;
mod store;
mod themes;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use ade_core::store::Store as Host;
use gpui_kit::{App, AppContext as _, Entity, Global, KeyBinding, SharedString, actions};

pub use self::model::{ChatWidth, Effective, Env, Identification, PreviewWidth, Scheme, Settings, TerminalChoices};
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
    /// Which of the terminal's font, size and colors the user chose here, over those of their Ghostty config.
    pub fn terminal_choices(&self) -> TerminalChoices {
        model::terminal_choices(&self.shown, &self.effective)
    }

    /// The name of the theme in use.
    pub fn theme_name(&self) -> SharedString {
        self.store.find(&self.effective.theme).map(|theme| theme.name.clone()).unwrap_or_default().into()
    }
}

/// Reads the saved appearance; the first window opens with `choice`.
pub fn install(cx: &mut App) {
    let store = Store::new(|key| storage::get(key, cx));
    let env = env(cx);
    let shown = store.shown();
    let effective = model::resolve(&shown, env);
    cx.set_global(Appearance { store, shown, effective, corrected: false });
    let families = cx.text_system().all_font_names();
    cx.set_global(Fonts(Some(families.into_iter().map(|name| name.to_lowercase()).collect())));
    let corrected = corrected(cx);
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
        let Some(window) = cx.active_window() else { return };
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

/// Whether the theme in use has text that could not be read on its own colors.
fn corrected(cx: &App) -> bool {
    let Appearance { store, effective, .. } = appearance(cx);
    let accent = look::accent_text(cx);
    store.find(&effective.theme).is_some_and(|theme| !corrections(theme, effective.mode, &accent).is_empty())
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
    let (choice, name) = (&look.choice, |value: serde_json::Value| value.as_str().unwrap_or_default().to_string());
    let mut marks = BTreeMap::from([
        ("data-theme", if look.dark { "dark" } else { "light" }.to_string()),
        ("data-high-contrast", choice.high_contrast.to_string()),
        ("data-reduced-motion", look.reduced_motion.to_string()),
        ("data-glass", (choice.glass < 1.).to_string()),
        ("data-chat-width", format!("{:?}", choice.chat_width).to_lowercase()),
        ("data-shared-panel-width", choice.shared_panel_width.to_string()),
        ("data-env-identification", name(serde_json::json!(shown.environment_identification))),
    ]);
    if store.previewing() {
        marks.insert("data-appearance-preview", "true".into());
    }
    let corrected = store.find(&effective.theme).map(|theme| corrections(theme, effective.mode, &look::accent_text(cx))).unwrap_or_default();
    if !corrected.is_empty() {
        marks.insert("data-appearance-legibility", corrected.into_keys().collect::<Vec<_>>().join(" "));
    }
    let mut variables = look::painted(cx);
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
    (marks, variables)
}

/// What the windows are painted with. Its colors stand on the system's accent, which `refresh` hears of later.
pub fn choice(cx: &App) -> Choice {
    let Appearance { store, shown, effective, .. } = appearance(cx);
    let accent = look::accent_text(cx);
    let code = |mode| store.visible(shown.theme(mode)).and_then(|theme| theme.syntax(mode).cloned()).unwrap_or_default();
    let own = |list: &str| if shown.separate_fonts { drawn(list, cx) } else { Vec::new() };
    Choice {
        dark: match shown.scheme {
            Scheme::System => None,
            Scheme::Light => Some(false),
            Scheme::Dark => Some(true),
        },
        light: written_over(store, shown, Mode::Light, effective.contrast, &accent),
        darks: written_over(store, shown, Mode::Dark, effective.contrast, &accent),
        code_light: code(Mode::Light),
        code_dark: code(Mode::Dark),
        sans: drawn(&shown.font_family_sans, cx),
        mono: drawn(&shown.font_family_code, cx),
        composer: own(&shown.font_family_composer),
        terminal: own(&shown.font_family_terminal),
        interface_size: shown.font_size_interface.into(),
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
    }
}

/// The variables the theme for `mode` and the contrast write over the sheet's.
fn written_over(store: &Store, shown: &Settings, mode: Mode, contrast: u16, accent: &str) -> BTreeMap<String, String> {
    let theme = store.visible(shown.theme(mode)).unwrap_or_else(|| themes::builtins()[0].clone());
    let mut over = colors_of(&theme, mode, accent);
    let sheet = |over: &BTreeMap<String, String>, name: &str| look::variable(mode == Mode::Dark, over, accent, name);
    let moved = model::contrast_overrides(contrast, |name| sheet(&over, name));
    over.extend(moved.into_iter().map(|(name, value)| (name.to_string(), value)));
    over
}

/// The variables `theme` sets for `mode`. A palette that is not the app's own is measured, and what would leave text
/// that cannot be read on what it is written on is changed until it can: no palette blanks an approval.
fn colors_of(theme: &Theme, mode: Mode, accent: &str) -> BTreeMap<String, String> {
    let mut over = palette_of(theme, mode, accent);
    over.extend(corrections(theme, mode, accent));
    over
}

fn palette_of(theme: &Theme, mode: Mode, accent: &str) -> BTreeMap<String, String> {
    let empty = themes::Palette::new();
    let palette = theme.palette(mode).unwrap_or(&empty);
    themes::TOKENS
        .iter()
        .filter_map(|(token, variable, _)| Some((variable.to_string(), palette.get(*token)?.clone())))
        // One that no engine reads is as if it were not there.
        .filter(|(_, value)| color::parse(&value.replace("ACCENT", accent), &|_| None).is_some())
        .collect()
}

/// What is written over the palette of a theme that is not the app's own.
fn corrections(theme: &Theme, mode: Mode, accent: &str) -> BTreeMap<String, String> {
    if theme.builtin {
        return BTreeMap::new();
    }
    let over = palette_of(theme, mode, accent);
    // A theme names its accent with a color of its own: `ACCENT` is the system's.
    let own_accent = over.get("--accent").is_some_and(|color| !color.contains("ACCENT"));
    let read = |name: &str| {
        let text = look::variable(mode == Mode::Dark, &over, accent, name)?;
        let color = color::parse(&text, &|name| look::variable(mode == Mode::Dark, &over, accent, name))?;
        // As a screen shows it: eight bits a channel.
        Some(color.map(|channel| (f64::from(channel) * 255.).round() / 255.))
    };
    legible::overrides(read, own_accent)
}

/// Paints every window as the store and the system are now.
pub fn refresh(cx: &mut App) {
    let env = env(cx);
    let appearance = cx.global_mut::<Appearance>();
    appearance.shown = appearance.store.shown();
    appearance.effective = model::resolve(&appearance.shown, env);
    let corrected = corrected(cx);
    cx.global_mut::<Appearance>().corrected = corrected;
    if look::is_installed(cx) {
        let choice = choice(cx);
        if look(cx).choice != choice {
            look::choose(choice, cx);
        }
    }
    cx.refresh_windows();
}

/// Changes the store, writes what it is to keep, and paints.
fn change<T>(cx: &mut App, change: impl FnOnce(&mut Store) -> T) -> T {
    let store = &mut cx.global_mut::<Appearance>().store;
    let answer = change(store);
    for (key, value) in store.writes() {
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

/// Whether glyphs keep their weight instead of being thickened, by the settings saved in `root`. The text system asks
/// once, before the first window, so a change holds from the next start.
pub fn smooths(root: &Path) -> bool {
    model::read_stored(storage::peek(root, model::STORAGE_KEY).as_deref()).settings.font_smoothing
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

    #[test]
    fn a_stranger_s_palette_is_measured_and_the_app_s_own_is_not() {
        let blank = themes::parse_import(r##"{"name":"Blank","mode":"dark","colors":{"background":"#000","foreground":"#000","ring":"rgb(foo)"}}"##, &[], None).unwrap().theme;
        let over = colors_of(&blank, Mode::Dark, "#3584e4");
        assert_eq!(over["--background"], "#000");
        assert_ne!(over["--foreground"], "#000");
        assert!(!over.contains_key("--focus-outline"));
        for theme in themes::builtins() {
            for mode in Mode::ALL {
                assert_eq!(colors_of(theme, mode, "#3584e4").len(), theme.palette(mode).unwrap().len());
                // And would pass if it were.
                let measured = colors_of(&Theme { builtin: false, ..theme.clone() }, mode, "#3584e4");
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
        let over = written_over(&store, &store.shown(), Mode::Dark, 150, "#3584e4");
        assert_eq!(over["--text-muted"], "color-mix(in oklab, oklch(0.74 0.02 235) 50%, var(--foreground))");
        assert_eq!(over["--border"], "color-mix(in oklab, oklch(0.32 0.03 235) 87.5%, var(--foreground))");
    }
}
