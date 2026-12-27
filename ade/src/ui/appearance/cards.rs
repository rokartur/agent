//! The cards of the appearance page: a theme's, which a pointer or the focus tries on, and those of the backgrounds of
//! an empty session (`ThemeCards` of `appearance-themes-panel.tsx`, `appearance-backdrops.tsx`).

use std::collections::HashMap;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FocusHandle, Hsla, KeyDownEvent, Role, SharedString, Subscription, Toggled, Window, div, px};

use super::controls::{Lines, aside, chip_color, chosen_ring, columns};
use super::model::Settings;
use super::page::AppearancePage;
use super::scenes::Scene;
use super::themes::{DEFAULT_THEME, Mode, Theme};
use super::{appearance, backdrop, change, dialogs, preview, set};
use crate::i18n::tr;
use crate::look::{color, look, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::settings::layout::problem;

/// What the shipped theme looks like, for its card: its palette is empty, as nothing is written over the app's colors.
fn shipped(mode: Mode) -> [&'static str; 3] {
    match mode {
        Mode::Light => ["oklch(0.992 0 0)", "oklch(0.21 0.006 285.885)", "oklch(0.488 0.217 264)"],
        Mode::Dark => ["black", "oklch(0.97 0 0)", "oklch(0.571 0.21 264)"],
    }
}

const SWATCH: [&str; 5] = ["background", "foreground", "primary.background", "danger.background", "success.background"];

fn swatch(theme: &Theme, mode: Mode, cx: &App) -> AnyElement {
    let colors: [Option<Hsla>; 5] = std::array::from_fn(|at| {
        let text = if theme.id == DEFAULT_THEME { shipped(mode).get(at).map(|text| text.to_string()) } else { theme.palette(mode)?.get(SWATCH[at]).cloned() }?;
        // The accent is shown whole, however much of it the theme takes.
        chip_color(if text.starts_with("ACCENT") { "ACCENT" } else { &text }, cx)
    });
    let inner = px(5.);
    let parts = colors.into_iter().enumerate().map(|(at, shown)| {
        let mut part = div().h_full().flex_basis(px(0.)).when_some(shown, |part, color| part.bg(color));
        part.style().flex_grow = Some(if at == 0 { 2.4 } else { 1. });
        part.when(at == 0, |part| part.rounded_l(inner)).when(at == 4, |part| part.rounded_r(inner))
    });
    div().flex().h(px(44.)).rounded(radius::MD).border_1().border_color(look(cx).border).children(parts).into_any_element()
}

/// The way an arrow goes along the cards.
fn step_of(key: &str) -> Option<isize> {
    match key {
        "right" | "down" => Some(1),
        "left" | "up" => Some(-1),
        _ => None,
    }
}

pub(super) struct Handle {
    pub focus: FocusHandle,
    _seen: Option<Subscription>,
}

/// The cards' own state: what has the focus, and what is being asked of the theme in use.
pub(super) struct Cards {
    group: FocusHandle,
    themes: HashMap<String, Handle>,
    scenes: Vec<FocusHandle>,
    keep: FocusHandle,
    delete: FocusHandle,
    confirming: Option<String>,
    problem: SharedString,
    _left: Subscription,
}

impl Cards {
    pub fn new(window: &mut Window, cx: &mut Context<AppearancePage>) -> Cards {
        let group = cx.focus_handle();
        let left = cx.on_focus_out(&group, window, |page, _, _, cx| page.try_on(None, cx));
        Cards {
            group,
            themes: HashMap::new(),
            scenes: (0..=Scene::ALL.len()).map(|_| cx.focus_handle()).collect(),
            keep: cx.focus_handle(),
            delete: cx.focus_handle(),
            confirming: None,
            problem: SharedString::default(),
            _left: left,
        }
    }
}

impl AppearancePage {
    /// Shows a theme while a pointer or the focus is on its card; None goes back to the chosen one.
    fn try_on(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            return;
        }
        let mode = appearance(cx).effective.mode;
        cx.defer(move |cx| preview(cx, id.map(|id| move |settings: &mut Settings| settings.set_theme(mode, &id))));
    }

    fn card(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> FocusHandle {
        if let Some(handle) = self.cards.themes.get(id) {
            return handle.focus.clone();
        }
        let (focus, of) = (cx.focus_handle(), id.to_string());
        let seen = cx.on_focus(&focus, window, move |page, _, cx| page.try_on(Some(of.clone()), cx));
        self.cards.themes.insert(id.into(), Handle { focus: focus.clone(), _seen: Some(seen) });
        focus
    }

    /// The theme cards and what can be done with the theme in use.
    pub(super) fn themes(&mut self, room: f32, lines: Lines, window: &mut Window, cx: &mut Context<Self>) -> Lines {
        let mode = appearance(cx).effective.mode;
        let store = &appearance(cx).store;
        let themes: Vec<Theme> = store.known().into_iter().filter(|theme| theme.supports(mode)).collect();
        // The chosen theme, not the one that is being tried on.
        let current = store.settings().theme(mode).to_string();
        let problems = store.problems().to_vec();
        let known: Vec<String> = store.known().into_iter().map(|theme| theme.id).collect();
        self.cards.themes.retain(|id, _| known.contains(id));
        let handles: Vec<FocusHandle> = themes.iter().map(|theme| self.card(&theme.id, window, cx)).collect();
        let stop = themes.iter().position(|theme| theme.id == current).unwrap_or_default();
        let chosen = themes.iter().find(|theme| theme.id == current).cloned();

        let cards: Vec<AnyElement> = themes
            .iter()
            .enumerate()
            .map(|(at, theme)| {
                let checked = theme.id == current;
                let kind = if theme.builtin {
                    "Built in".into()
                } else if theme.published {
                    tr("Published", cx)
                } else {
                    "Yours".into()
                };
                let (handle, all, step) = (handles[at].clone(), handles.clone(), at);
                let (hovered, id, name) = (theme.id.clone(), theme.id.clone(), theme.name.clone());
                let look = look(cx);
                let words = div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w_0()
                    .child(text(div(), 500, 14., 20.).child(theme.name.clone()))
                    .child(text(div(), 400, 12., 16.).text_color(look.text_secondary).child(kind.clone()));
                card(("theme", at), &handle, checked, at == stop, format!("{} {kind}", theme.name).into(), 10., window, cx)
                    .data("class", "appearance-theme")
                    .data("theme-id", &theme.id)
                    .p(px(10.))
                    .items_stretch()
                    // A pointer that moves over a card tries it on. One that a closing dialog leaves over a card has not
                    // moved: the theme just chosen or brought in stays the one that is shown.
                    .on_mouse_move(cx.listener(move |page, _, _, cx| page.try_on(Some(hovered.clone()), cx)))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        let _ = set(cx, |settings| settings.set_theme(mode, &id));
                        page.say(format!("{name} is the {} theme.", mode.name()), cx);
                    }))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let Some(way) = step_of(&event.keystroke.key).filter(|_| !event.keystroke.modifiers.modified()) else { return };
                        cx.stop_propagation();
                        all[(step as isize + way).rem_euclid(all.len() as isize) as usize].focus(window, cx);
                    })
                    .child(swatch(theme, mode, cx))
                    .child(words)
                    .into_any_element()
            })
            .collect();
        let group = div()
            .id("themes")
            .track_focus(&self.cards.group)
            .role(Role::RadioGroup)
            .aria_label(format!("Theme for {} mode", mode.name()))
            .grid()
            .grid_cols(columns(room - 32., 168.))
            .gap(px(12.))
            .p(px(16.))
            .on_hover(cx.listener(|page, inside: &bool, _, cx| {
                if !inside {
                    page.try_on(None, cx);
                }
            }))
            .children(cards);
        let note = |words: String, cx: &App| aside(words, cx).px(px(16.)).pb(px(12.));
        let mut lines = lines.other(group).other(self.actions(chosen.as_ref(), window, cx));
        if !problems.is_empty() {
            let list = problems.into_iter().map(|problem| div().flex().gap(px(8.)).pl(px(8.)).child("•").child(div().min_w_0().flex_1().child(problem)));
            lines = lines.other(note(tr("Files in the themes folder that are not used:", cx).to_string(), cx).children(list));
        }
        if chosen.as_ref().is_some_and(|theme| theme.css.is_some()) {
            lines = lines.other(note("This theme carries CSS. It is kept with the theme and not applied: this version of Agent is not a web page.".into(), cx));
        }
        if appearance(cx).corrected {
            lines = lines.other(note("This theme has text that could not be read on its backgrounds. Agent changed those colors as little as it takes to read it.".into(), cx));
        }
        lines
    }

    fn actions(&mut self, theme: Option<&Theme>, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let label = format!("Actions for {}", theme.map_or("the theme", |theme| &theme.name));
        let row = div().id("theme actions").role(Role::Group).aria_label(label).flex().flex_wrap().gap(px(4.)).px(px(16.)).pb(px(14.));
        let Some(theme) = theme.cloned() else { return row.into_any_element() };
        let small = |id: &'static str, variant: Variant, label: String| Button::new(id).size_of(Size::Sm).variant(variant).label(label);
        let (id, name) = (theme.id.clone(), theme.name.clone());
        let edited = id.clone();
        let mut row = row
            .child(
                small("edit", Variant::Secondary, if theme.own() { "Edit…" } else { "Customize…" }.into())
                    .on_click(cx.listener(move |page, _, window, cx| page.edit(Some(edited.clone()), window, cx))),
            )
            .child(small("duplicate", Variant::Ghost, "Duplicate".into()).on_click(cx.listener({
                let (id, name) = (id.clone(), name.clone());
                move |page, _, _, cx| {
                    let made = change(cx, |store| store.duplicate(&id));
                    if made.is_ok() {
                        page.say(format!("Duplicated {name}."), cx);
                    }
                    page.cards.problem = made.err().unwrap_or_default().into();
                    cx.notify();
                }
            })))
            .child(small("export", Variant::Ghost, "Export…".into()).on_click(cx.listener({
                let theme = theme.clone();
                move |_, _, window, cx| dialogs::export(theme.clone(), cx.weak_entity(), window, cx)
            })));
        if theme.own() {
            row = row.child(small("rename", Variant::Ghost, "Rename…".into()).on_click(cx.listener({
                let theme = theme.clone();
                move |_, _, window, cx| dialogs::rename(&theme, cx.weak_entity(), window, cx)
            })));
            if self.cards.confirming.as_ref() == Some(&id) {
                let delete = small("delete now", Variant::Secondary, format!("Delete {name}")).on_click(cx.listener({
                    let (id, name) = (id.clone(), name.clone());
                    move |page, _, window, cx| {
                        let done = change(cx, |store| store.remove(&id));
                        page.cards.confirming = None;
                        page.say(done.err().unwrap_or_else(|| format!("Deleted {name}. Undo brings it back.")), cx);
                        // The question is gone, and so is the theme: the focus goes to the one in use.
                        let current = appearance(cx).store.settings().theme(appearance(cx).effective.mode).to_string();
                        page.card(&current, window, cx).focus(window, cx);
                    }
                }));
                let keep = small("keep", Variant::Ghost, "Keep".into()).track_focus(&self.cards.keep).on_click(cx.listener(|page, _, window, cx| {
                    page.cards.confirming = None;
                    page.cards.delete.focus(window, cx);
                    cx.notify();
                }));
                row = row.child(delete).child(keep);
            } else {
                row = row.child(small("delete", Variant::Ghost, "Delete…".into()).track_focus(&self.cards.delete).on_click(cx.listener(move |page, _, window, cx| {
                    page.cards.confirming = Some(id.clone());
                    // On the answer that changes nothing.
                    page.cards.keep.focus(window, cx);
                    cx.notify();
                })));
            }
        }
        let words = self.cards.problem.clone();
        row.children((!words.is_empty()).then(|| problem(words, cx).w_full())).into_any_element()
    }

    /// The backgrounds of an empty session: one card for each picture, and one for none.
    pub(super) fn backdrops(&mut self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = appearance(cx).store.settings().backdrop;
        let handles = self.cards.scenes.clone();
        let cards: Vec<AnyElement> = std::iter::once(None)
            .chain(Scene::ALL.map(Some))
            .enumerate()
            .map(|(at, scene)| {
                let (name, checked, all) = (scene.map_or("None", Scene::name), scene == current, handles.clone());
                let picture = scene.map(|scene| window.with_id(scene.id(), |window| backdrop::preview(scene, radius::MD, window, cx)));
                let picture = div().id("picture").data("class", "appearance-picture").h(px(88.)).rounded(radius::MD).overflow_hidden().bg(look(cx).background).children(picture);
                text(card(("backdrop", at), &handles[at], checked, checked, name.into(), 10., window, cx), 500, 13., 18.)
                    .data("class", "appearance-backdrop")
                    .px(px(6.))
                    .pt(px(6.))
                    .pb(px(8.))
                    .items_stretch()
                    .on_click(cx.listener(move |page, _, _, cx| {
                        let _ = set(cx, |settings| settings.backdrop = scene);
                        page.say(if scene.is_none() { "New sessions have no background.".into() } else { format!("{name} is the background of new sessions.") }, cx);
                    }))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let Some(way) = step_of(&event.keystroke.key).filter(|_| !event.keystroke.modifiers.modified()) else { return };
                        cx.stop_propagation();
                        all[(at as isize + way).rem_euclid(all.len() as isize) as usize].focus(window, cx);
                    })
                    .child(picture)
                    .child(div().text_center().child(name))
                    .into_any_element()
            })
            .collect();
        let columns = columns(room - 32., 150.);
        div().id("backdrops").role(Role::RadioGroup).aria_label("New session background").grid().grid_cols(columns).gap(px(12.)).px(px(16.)).pb(px(16.)).children(cards).into_any_element()
    }
}

/// A card that is one of several.
#[allow(clippy::too_many_arguments)]
fn card(id: impl Into<gpui_kit::ElementId>, focus: &FocusHandle, checked: bool, stop: bool, name: SharedString, corner: f32, window: &mut Window, cx: &mut App) -> gpui_kit::base::Button {
    let ring = focus_visible(focus, window).then(|| focus_ring(px(corner), 1., 2., cx));
    let look = look(cx);
    let strong = look.border_strong;
    let edge = if checked { look.accent } else { look.border };
    gpui_kit::base::Button::new(id)
        .track_focus(focus)
        .tab_stop(stop)
        .role(Role::RadioButton)
        .accessibility_label(name)
        .aria_toggled(if checked { Toggled::True } else { Toggled::False })
        .relative()
        .flex()
        .flex_col()
        .justify_start()
        .min_w_0()
        .gap(px(8.))
        .rounded(px(corner))
        .border_1()
        .border_color(edge)
        .bg(look.surface_raised)
        .cursor_pointer()
        .when(!checked, |card| card.hover(move |style| style.border_color(strong)))
        .children(checked.then(|| chosen_ring(cx)))
        .children(ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_colors_are_colors() {
        for mode in Mode::ALL {
            assert!(shipped(mode).iter().all(|text| color::parse(text, &|_| None).is_some()));
        }
    }
}
