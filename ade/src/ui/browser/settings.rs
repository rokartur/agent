//! Settings → Browser: what the browser keeps on this device (`browser-settings.tsx`). At a project's scope the rows
//! are read-only, because no project overrides them. The rows, their text, order and ids are T3 Code's; license in
//! web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;

use ade_host::browser::import::{BrowserImportSource, BrowserImportSources};
use gpui_kit::component::input::{Escape, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, IntoElement, SharedString, Subscription, Window, div, px};

use super::address::{Engine, is_search_template};
use super::device_bar::rotated;
use super::import::{self, built_in};
use super::keys::{ZOOM_LEVELS, zoom_label};
use super::prefs::{self, Appearance, CUSTOM_SEARCH_MAX, PROFILE_NAME_MAX, PROFILES_MAX, Preferences, Profile};
use super::viewport::{Extent, LONGEST, PRESETS, Preset, SHORTEST, Viewport, extent, is_size};
use super::{api, recording};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::menu::{Align, Item, Items, Menu};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::settings::forms::{Confirm, confirm};
use crate::ui::settings::layout::{Combo, Group, Row, Section, advanced, inert, press};

/// What the way back to the default is called, and how it goes.
type Reset = (&'static str, fn(&mut Preferences));

pub const PROFILES_ROW: &str = "browser-profiles";
const VIEWPORT_ROW: &str = "browser-default-viewport";
const ZOOM_ROW: &str = "browser-default-zoom";
const APPEARANCE_ROW: &str = "browser-default-appearance";

const FILL: &str = "fill";
const RESPONSIVE: &str = "responsive";
/// The size "Responsive" starts from when the default was the panel's own.
const RESPONSIVE_SEED: Extent = extent(1280., 800.);

/// What the list shows as chosen for a default viewport.
fn viewport_choice(viewport: Viewport) -> &'static str {
    match viewport {
        Viewport::Fill => FILL,
        Viewport::Free(_) => RESPONSIVE,
        Viewport::Preset(id, _) => id,
    }
}

/// The default viewport after `choice` was picked from the list; a size already set is kept for "Responsive".
fn choose_viewport(current: Viewport, choice: &str) -> Viewport {
    match choice {
        FILL => Viewport::Fill,
        RESPONSIVE => Viewport::Free(current.size().unwrap_or(RESPONSIVE_SEED)),
        choice => Preset::of(choice).map_or(current, |preset| Viewport::preset(preset, None)),
    }
}

/// The default viewport with one side typed in: a size of its own, or what it was when the number is not a size.
fn with_dimension(current: Viewport, width: bool, typed: &str) -> Viewport {
    let (Some(size), Ok(typed)) = (current.size(), typed.trim().parse::<f64>()) else { return current };
    let next = if width { Extent { width: typed, ..size } } else { Extent { height: typed, ..size } };
    if !is_size(next) || next == size { current } else { Viewport::Free(next) }
}

type Commit = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What a `draft` field is.
struct Field {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    placeholder: SharedString,
    longest: usize,
    disabled: bool,
}

/// A text field that writes when the user is done with it: on Enter and on leaving. Escape takes the stored value back.
fn draft(field: Field, commit: impl Fn(&str, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    struct Draft {
        input: Entity<InputState>,
        stored: SharedString,
        commit: Commit,
        _typed: Subscription,
    }
    let Field { id, label, value, placeholder, longest, disabled } = field;
    let commit: Commit = Rc::new(commit);
    let kept = window.use_keyed_state(id, cx, |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value.clone()).placeholder(placeholder));
        let typed = cx.subscribe_in(&input, window, move |this: &mut Draft, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let typed = input.read(cx).value();
                if typed.encode_utf16().count() > longest {
                    let mut units = 0;
                    let kept: String = typed
                        .chars()
                        .take_while(|letter| {
                            units += letter.len_utf16();
                            units <= longest
                        })
                        .collect();
                    input.update(cx, |input, cx| input.set_value(kept, window, cx));
                }
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                let (typed, commit) = (input.read(cx).value(), this.commit.clone());
                if typed != this.stored {
                    let (kept, input) = (cx.entity(), input.clone());
                    window.defer(cx, move |window, cx| {
                        commit(&typed, window, cx);
                        // What was not taken goes back; what was arrives with the next frame.
                        let stored = kept.read(cx).stored.clone();
                        input.update(cx, |input, cx| input.set_value(stored, window, cx));
                    });
                }
            }
            _ => {}
        });
        Draft { input, stored: value.clone(), commit: commit.clone(), _typed: typed }
    });
    let input = kept.read(cx).input.clone();
    // Another window, or the reset beside the row, changed what is stored.
    if kept.read(cx).stored != value {
        input.update(cx, |input, cx| input.set_value(value.clone(), window, cx));
    }
    kept.update(cx, |kept, _| (kept.stored, kept.commit) = (value, commit));
    let field = Input::new(&input, label).disabled(disabled).w_full();
    div()
        .w_full()
        .capture_action(move |_: &Escape, window, cx| {
            // The page's own Escape closes Settings; a draft is put back first.
            let stored = kept.read(cx).stored.clone();
            let input = kept.read(cx).input.clone();
            if input.read(cx).value() != stored {
                cx.stop_propagation();
                input.update(cx, |input, cx| input.set_value(stored, window, cx));
            }
        })
        .child(field)
        .into_any_element()
}

fn change(set: impl FnOnce(&mut Preferences) + 'static) -> impl FnOnce(&mut App) {
    move |cx| prefs::change(cx, set)
}

/// The rows of this device's browser; `read_only` at a project's scope.
pub fn settings_page(read_only: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    follow(window, cx);
    let preferences = prefs::get(cx);
    let reason = tr("Saved on this device. Select This device to change it.", cx);
    let guard = |id: &'static str, title: &SharedString, control: AnyElement, window: &mut Window, cx: &mut App| {
        if read_only { inert(ElementId::Name(format!("{id} inert").into()), reason.clone(), title.clone(), control, window, cx).into_any_element() } else { control }
    };
    // One of the rows with a list of choices or a switch, and its way back to the default.
    let row = |id: &'static str, title: &'static str, words: &'static str, reset: Option<Reset>, control: AnyElement, window: &mut Window, cx: &mut App| {
        let title = tr(title, cx);
        let control = guard(id, &title, control, window, cx);
        let row = Row::new(title).id(id).description(tr(words, cx)).control(control);
        match reset.filter(|_| !read_only) {
            Some((label, back)) => row.reset(tr(label, cx), move |_, cx| change(back)(cx)),
            None => row,
        }
    };

    let floating = Switch::new("floating", preferences.auto_float).name(tr("Floating browser preview", cx)).on_change(|on, _, cx| prefs::change(cx, |preferences| preferences.auto_float = on));
    let floating = row(
        "browser-floating-preview",
        "Floating browser preview",
        "Show pages opened by the agent over the conversation. Turn off to use the browser panel.",
        (!preferences.auto_float).then_some(("Reset floating browser preview", |preferences| preferences.auto_float = true)),
        floating.into_any_element(),
        window,
        cx,
    );
    let recording = recording::controls(cx);
    let recording = row("browser-recording", "Tab recording", "Choose the target frame rate and overlays for recordings saved in Downloads.", None, recording, window, cx);
    let links = Select::new("links", tr("Open links in", cx), if preferences.links_inside { "builtin" } else { "system" })
        .options([Choice::new("system", tr("System browser", cx)), Choice::new("builtin", tr("Built-in browser", cx))])
        .on_change(|value, _, cx| {
            let inside = value == "builtin";
            prefs::change(cx, |preferences| preferences.links_inside = inside);
        });
    let links = row(
        "browser-open-links",
        "Open links in",
        "Where to open web links from the terminal.",
        preferences.links_inside.then_some(("Reset open links in to default", |preferences| preferences.links_inside = false)),
        Combo(links).into_any_element(),
        window,
        cx,
    );
    let label = |engine: Engine, cx: &App| if engine == Engine::Custom { tr("Custom", cx) } else { engine.label().into() };
    let engines: Vec<Choice> = Engine::ALL.iter().map(|engine| Choice::new(engine.id(), label(*engine, cx))).collect();
    let engine = Select::new("engine", tr("Search engine", cx), preferences.engine.id()).options(engines).on_change(|value, _, cx| {
        if let Some(engine) = Engine::of(value) {
            prefs::change(cx, |preferences| preferences.engine = engine);
        }
    });
    let changed = preferences.engine != Engine::DuckDuckGo || !preferences.custom_search.is_empty();
    let engine = row(
        "browser-search-engine",
        "Search engine",
        "What the address bar searches when you type something that isn't a URL.",
        changed.then_some(("Reset search engine to default", |preferences| (preferences.engine, preferences.custom_search) = (Engine::DuckDuckGo, String::new()))),
        Combo(engine).into_any_element(),
        window,
        cx,
    );
    let custom = (preferences.engine == Engine::Custom).then(|| {
        let field = Field {
            id: "custom search".into(),
            label: tr("Custom search URL", cx),
            value: preferences.custom_search.clone().into(),
            placeholder: "https://example.com/search?q=%s".into(),
            longest: CUSTOM_SEARCH_MAX,
            disabled: false,
        };
        let field = draft(field, |typed, _, cx| prefs::change(cx, |preferences| preferences.custom_search = typed.trim().into()), window, cx);
        // The width a page gives a field that says none.
        let field = div().w_full().min_w(px(180.)).child(field).into_any_element();
        let row = row("browser-custom-search-url", "Custom search URL", "Use %s where the search terms go.", None, field, window, cx);
        let usable = is_search_template(&preferences.custom_search);
        row.status((!usable).then(|| tr("Enter an http or https URL containing %s. Searches use DuckDuckGo until then.", cx)))
    });
    let profiles = profiles(&preferences, read_only, window, cx);
    let rows = Group::new().child(profiles).child(floating).child(recording).child(links).child(engine).children(custom);

    let targets = [VIEWPORT_ROW, ZOOM_ROW, APPEARANCE_ROW].map(SharedString::from);
    let fold = advanced(
        &targets,
        |window, cx| {
            let viewport = preferences.viewport;
            let control = viewport_control(viewport, window, cx);
            let size = row(
                VIEWPORT_ROW,
                "Default browser viewport",
                "Tab size for you and agents. Fill fits the panel; other sizes show the device toolbar.",
                (viewport != Viewport::Fill).then_some(("Reset default browser viewport to default", |preferences| preferences.viewport = Viewport::Fill)),
                control,
                window,
                cx,
            );
            let zoom = Select::new("zoom", tr("Default browser zoom", cx), preferences.zoom.to_string()).options(ZOOM_LEVELS.map(|level| Choice::new(level.to_string(), zoom_label(level)))).on_change(
                |value, _, cx| {
                    if let Some(level) = ZOOM_LEVELS.into_iter().find(|level| level.to_string() == value.as_ref()) {
                        prefs::change(cx, |preferences| preferences.zoom = level);
                    }
                },
            );
            let zoom = row(
                ZOOM_ROW,
                "Default browser zoom",
                "Page zoom applied to new browser tabs.",
                (preferences.zoom != 1.).then_some(("Reset default browser zoom to default", |preferences| preferences.zoom = 1.)),
                Combo(zoom).into_any_element(),
                window,
                cx,
            );
            let names = [(Appearance::System, "System"), (Appearance::Light, "Light"), (Appearance::Dark, "Dark")];
            let appearance = Select::new("appearance", tr("Default browser appearance", cx), preferences.appearance.id())
                .options(names.map(|(appearance, name)| Choice::new(appearance.id(), tr(name, cx))))
                .on_change(|value, _, cx| {
                    if let Some(appearance) = Appearance::of(value) {
                        prefs::change(cx, |preferences| preferences.appearance = appearance);
                    }
                });
            let appearance = row(
                APPEARANCE_ROW,
                "Default browser appearance",
                "The color scheme pages are told to prefer. System follows your OS setting.",
                (preferences.appearance != Appearance::System).then_some(("Reset default browser appearance to default", |preferences| preferences.appearance = Appearance::System)),
                Combo(appearance).into_any_element(),
                window,
                cx,
            );
            vec![Group::new().child(size).child(zoom).child(appearance).into_any_element()]
        },
        window,
        cx,
    );
    Section::new(tr("Browsing", cx)).id("browser").child(rows).child(fold).into_any_element()
}

/// Draws the page again whenever the preferences change, in another window too.
fn follow(window: &mut Window, cx: &mut App) {
    window.use_keyed_state("browser preferences", cx, |_, cx| crate::storage::observe(prefs::KEY, cx, |_, _, cx| cx.notify()));
}

fn viewport_control(viewport: Viewport, window: &mut Window, cx: &mut App) -> AnyElement {
    let presets = PRESETS.iter().enumerate().map(|(at, preset)| {
        let choice = Choice::new(preset.id, preset.label).row(div().whitespace_nowrap().child(format!("{}  {}", preset.label, preset.detail())));
        if at == 0 { choice.group(tr("Standard", cx)) } else { choice }
    });
    let choices: Vec<Choice> = [Choice::new(FILL, tr("Fill panel", cx)), Choice::new(RESPONSIVE, tr("Responsive", cx))].into_iter().chain(presets).collect();
    let select = Select::new("viewport", tr("Default browser viewport", cx), viewport_choice(viewport))
        .options(choices)
        .on_change(|choice, _, cx| prefs::change(cx, |preferences| preferences.viewport = choose_viewport(preferences.viewport, choice)));
    let sized = viewport.size().map(|size| {
        let side = |width: bool, window: &mut Window, cx: &mut App| {
            let field = Field {
                id: if width { "viewport width" } else { "viewport height" }.into(),
                label: tr(if width { "Default viewport width" } else { "Default viewport height" }, cx),
                value: if width { size.width } else { size.height }.to_string().into(),
                placeholder: SHORTEST.to_string().into(),
                longest: LONGEST.to_string().len(),
                disabled: false,
            };
            let field = draft(field, move |typed, _, cx| prefs::change(cx, |preferences| preferences.viewport = with_dimension(preferences.viewport, width, typed)), window, cx);
            let times = (!width).then(|| text(div(), 400, 12., 16.).text_color(look(cx).text_muted).child("×"));
            div().flex().w(px(80.)).items_center().gap(px(4.)).children(times).child(field)
        };
        let (width, height) = (side(true, window, cx), side(false, window, cx));
        let name = tr(if size.height >= size.width { "Rotate to landscape" } else { "Rotate to portrait" }, cx);
        let turn = Button::new("rotate")
            .variant(Variant::Ghost)
            .size_of(Size::Sm)
            .label(tr("Rotate", cx))
            .name(name)
            .on_click(|_, _, cx| prefs::change(cx, |preferences| preferences.viewport = rotated(preferences.viewport)));
        [width.into_any_element(), height.into_any_element(), turn.into_any_element()]
    });
    div().flex().flex_wrap().items_center().justify_end().gap(px(8.)).child(Combo(select)).children(sized.into_iter().flatten()).into_any_element()
}

/// What the row of the profiles keeps while the page is shown.
#[derive(Default)]
struct Shown {
    /// The browsers cookies can come from; None while they are looked for.
    found: Option<BrowserImportSources>,
    notice: Option<(SharedString, bool)>,
}

/// Why no browser is in the menu that adds a profile; None when there are some.
fn no_sources(found: Option<&BrowserImportSources>, cx: &App) -> Option<SharedString> {
    match found {
        None => Some(tr("Looking for browsers…", cx)),
        Some(BrowserImportSources { denied_by: Some(owner), .. }) => Some(tr_with("{organization}'s policy does not allow importing browser cookies.", &[("organization", owner)], cx)),
        Some(found) if found.sources.is_empty() => Some(tr("No supported browsers found", cx)),
        Some(_) => None,
    }
}

fn source_items(items: Items, found: Option<&BrowserImportSources>, cx: &App) -> Items {
    match (no_sources(found, cx), found) {
        (None, Some(found)) => items.items(found.sources.iter().cloned().map(|source: BrowserImportSource| {
            Item::new(source.name.clone()).on_select(move |window, cx| {
                import::open(source.clone(), window, cx);
            })
        })),
        (why, _) => items.item(Item::new(why.unwrap_or_default()).disabled(true)),
    }
}

/// The profiles that keep something, each with its name to change, the mark of the one new tabs open in, and what can
/// be done to it: made the default, cleared, removed with all it kept. Incognito is not listed: it keeps nothing.
fn profiles(preferences: &Preferences, read_only: bool, window: &mut Window, cx: &mut App) -> Row {
    let shown = window.use_keyed_state("browser profiles shown", cx, |_, _| Shown::default());
    let at_limit = preferences.profiles.len() >= PROFILES_MAX;
    let (listed, looked) = (shown.clone(), shown.clone());
    let add = Menu::new("add profile")
        .disabled(read_only)
        .align(Align::End)
        .trigger(move |trigger| Trigger(trigger, read_only))
        .on_change(move |open, window, cx| {
            // Each time the menu opens: a browser may have been installed, or quit, since.
            if open {
                let (looked, answer) = (looked.clone(), import::sources(host::label(window, cx), None, cx));
                cx.spawn(async move |cx| {
                    let answer = answer.await;
                    looked.update(cx, |shown, cx| {
                        shown.found = answer.ok().or(shown.found.take()).or(Some(BrowserImportSources { denied_by: None, sources: Vec::new() }));
                        cx.notify();
                    });
                })
                .detach();
            }
        })
        .content(move |items, _, cx| {
            let blank = Item::new(tr("Blank profile", cx)).disabled(at_limit).on_select(|_, cx| {
                let name = tr("New profile", cx);
                prefs::change(cx, |preferences| preferences.add_profile(&name, prefs::new_profile_id()));
            });
            let items = items.item(blank).items(at_limit.then(|| Item::new(tr("You’ve reached the profile limit", cx)).disabled(true)));
            source_items(items.separator().label(tr("Import from", cx)), listed.read(cx).found.as_ref(), cx)
        });
    let danger = look(cx).danger;
    let notice = shown.read(cx).notice.clone().map(|(words, failed)| div().when(failed, |line| line.text_color(danger)).child(words));
    let title = tr("Browser profiles", cx);
    let border = look(cx).border_subtle;
    let lines: Vec<_> = preferences.kept_profiles().into_iter().map(|profile| line(profile, preferences, read_only, &shown, window, cx)).collect();
    let lines = lines.into_iter().enumerate().map(|(at, line)| line.when(at > 0, |line| line.border_t_1().border_color(border)));
    let list = div().id("profiles").role(gpui_kit::Role::List).aria_label(title.clone()).mt(px(8.)).overflow_hidden().rounded(radius::LG).border_1().border_color(border).children(lines);
    Row::new(title).id(PROFILES_ROW).description(tr("Profiles separate cookies and logins. An incognito tab keeps nothing once it is closed.", cx)).status(notice).control(add).child(list)
}

/// The button of the menu that adds a profile.
#[derive(IntoElement)]
struct Trigger(crate::ui::kit::menu::Trigger, bool);

impl RenderOnce for Trigger {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        Button::new("add").variant(Variant::Secondary).size_of(Size::Sm).icon("plus", 14.).label(tr("Add profile", cx)).disabled(self.1).track_focus(&self.0.focus)
    }
}

fn line(profile: Profile, preferences: &Preferences, read_only: bool, shown: &Entity<Shown>, window: &mut Window, cx: &mut App) -> gpui_kit::Div {
    let own = !built_in(&profile.id);
    let known = profile.id.clone();
    let default = profile.id == preferences.default_profile;
    let name: SharedString = if own { profile.name.clone().into() } else { tr(&profile.name, cx) };
    let title = if own {
        let field = Field {
            id: ElementId::Name(format!("name {}", profile.id).into()),
            label: tr_with("Rename {name}", &[("name", &name)], cx),
            value: profile.name.clone().into(),
            placeholder: SharedString::default(),
            longest: PROFILE_NAME_MAX,
            disabled: read_only,
        };
        let id = profile.id.clone();
        let field = draft(field, move |typed, _, cx| prefs::change(cx, |preferences| preferences.rename_profile(&id, typed)), window, cx);
        div().w_full().max_w(px(224.)).child(field)
    } else {
        text(div(), 400, 14., 20.).truncate().child(name.clone())
    };
    let options = tr_with("{name} options", &[("name", &name)], cx);
    let shown = shown.clone();
    let id = profile.id.clone();
    let menu = Menu::new(ElementId::Name(format!("options {id}").into())).disabled(read_only).align(Align::End).trigger(move |trigger| More { trigger, name: options, disabled: read_only }).content(
        move |items, _, cx| {
            let (chosen, cleared, removed) = (profile.clone(), profile.clone(), profile.clone());
            let (notice, gone) = (shown.clone(), shown.clone());
            let choose = Item::new(tr("Set as default", cx)).disabled(default).on_select(move |_, cx| {
                let id = chosen.id.clone();
                prefs::change(cx, |preferences| preferences.default_profile = id);
            });
            let clear = Item::new(tr("Clear cookies and cache", cx)).on_select(move |window, cx| clear(&cleared, &notice, window, cx));
            let remove = own.then(|| Item::new(tr("Remove profile and data", cx)).danger().on_select(move |window, cx| remove(&removed, &gone, window, cx)));
            items.item(choose).item(clear).items(remove)
        },
    );
    let (muted, secondary) = (look(cx).surface_muted, look(cx).text_secondary);
    let mark = default.then(|| text(div(), 400, 12., 16.).flex_none().rounded(radius::MD).bg(muted).px(px(6.)).py(px(2.)).text_color(secondary).child(tr("Default", cx)));
    div()
        .data("browser-profile", known)
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(12.))
        .py(px(8.))
        .child(div().flex().min_w_0().flex_1().items_center().gap(px(8.)).child(title).children(mark))
        .child(menu)
}

/// The button of a profile's menu.
#[derive(IntoElement)]
struct More {
    trigger: crate::ui::kit::menu::Trigger,
    name: SharedString,
    disabled: bool,
}

impl RenderOnce for More {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = look(cx);
        let (over, strong, secondary) = (look.surface_muted, look.foreground, look.text_secondary);
        let secondary = if self.disabled { fade(secondary, 0.4) } else { secondary };
        press("more", self.name, radius::MD, 0., window, cx)
            .track_focus(&self.trigger.focus)
            .disabled(self.disabled)
            // As high as a line of text around it, with the icon on its baseline.
            .px(px(6.))
            .pt(px(8.))
            .pb(px(12.))
            .text_color(secondary)
            .when(!self.disabled, |button| button.hover(move |style| style.bg(over).text_color(strong)))
            .child(icon("ellipsis-vertical", 16.))
    }
}

fn say(shown: &Entity<Shown>, notice: Option<(SharedString, bool)>, cx: &mut App) {
    shown.update(cx, |shown, cx| {
        shown.notice = notice;
        cx.notify();
    });
}

fn clear(profile: &Profile, shown: &Entity<Shown>, window: &mut Window, cx: &mut App) {
    say(shown, None, cx);
    let answer = api::clear_profile(host::label(window, cx), profile.id.clone(), false, cx);
    let (shown, name) = (shown.clone(), profile.name.clone());
    cx.spawn(async move |cx| {
        let failed = answer.await.is_err();
        cx.update(|cx| {
            let words = if failed { "Could not clear {name}'s data" } else { "Cleared {name}'s cookies and cache" };
            say(&shown, Some((tr_with(words, &[("name", &name)], cx), failed)), cx);
        });
    })
    .detach();
}

fn remove(profile: &Profile, shown: &Entity<Shown>, window: &mut Window, cx: &mut App) {
    let ask = Confirm {
        title: tr_with("Remove “{name}”?", &[("name", &profile.name)], cx),
        description: tr("Its cookies and logins are deleted. Tabs already open in this profile stay open until you close them.", cx),
        button: tr("Remove profile", cx),
        danger: true,
    };
    let (id, shown) = (profile.id.clone(), shown.clone());
    let remove = move |window: &mut Window, cx: &mut App| {
        // The data first: a profile still listed can be removed again, one that is gone cannot.
        let answer = api::clear_profile(host::label(window, cx), id.clone(), true, cx);
        let (id, shown) = (id.clone(), shown.clone());
        cx.spawn(async move |cx| {
            let answer = answer.await;
            cx.update(|cx| {
                answer.map_err(|_| tr("Profile data could not be deleted. Try again.", cx).to_string())?;
                prefs::change(cx, |preferences| preferences.remove_profile(&id));
                say(&shown, None, cx);
                Ok(())
            })
        })
    };
    confirm(ask, remove, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_viewport_is_the_panels_own_a_named_size_or_one_typed_in() {
        let first = &PRESETS[0];
        let (named, typed) = (Viewport::preset(first, None), Viewport::Free(extent(500., 400.)));
        assert_eq!([Viewport::Fill, typed, named].map(viewport_choice), ["fill", "responsive", first.id]);
        // "Responsive" starts from the size there was, and from 1280 × 800 when there was none.
        assert_eq!(choose_viewport(Viewport::Fill, "responsive"), Viewport::Free(extent(1280., 800.)));
        assert_eq!(choose_viewport(named, "responsive"), Viewport::Free(first.size));
        assert_eq!(choose_viewport(named, "fill"), Viewport::Fill);
        assert_eq!(choose_viewport(Viewport::Fill, first.id), named);
        // A choice the list does not have changes nothing.
        assert_eq!(choose_viewport(named, "elsewhere"), named);
        assert_eq!(with_dimension(typed, true, "640"), Viewport::Free(extent(640., 400.)));
        assert_eq!(with_dimension(typed, false, " 900 "), Viewport::Free(extent(500., 900.)));
        // A named size with one side typed over is a size of its own.
        assert_eq!(with_dimension(named, true, &(first.size.width + 1.).to_string()), Viewport::Free(extent(first.size.width + 1., first.size.height)));
        for refused in ["", "  ", "wide", "0", "-5", "12.5", "100000", "500"] {
            assert_eq!(with_dimension(typed, true, refused), typed, "{refused}");
        }
        assert_eq!(with_dimension(Viewport::Fill, true, "640"), Viewport::Fill);
    }
}
