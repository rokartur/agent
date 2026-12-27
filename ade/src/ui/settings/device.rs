//! Rows of the preferences this device keeps alone (`prefs`), and "Restore device defaults" over all of them.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, px};

use super::layout::{Combo, Row, inert, press};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::prefs::{self, Preferences};
use crate::storage;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::popover::{Align, Popover, closes};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;

/// Why a device preference takes no input at a project's scope.
const DEVICE_ONLY: &str = "Saved on this device. Select This device to change it.";

pub(super) fn reason(cx: &App) -> SharedString {
    tr(DEVICE_ONLY, cx)
}

/// `control`, or what shows its value without taking input where the page edits another scope than this device.
pub(super) fn guard(read_only: bool, title: SharedString, control: impl IntoElement, window: &mut Window, cx: &mut App) -> AnyElement {
    if !read_only {
        return control.into_any_element();
    }
    let id: SharedString = format!("inert {title}").into();
    let reason = reason(cx);
    inert(id, reason, title, control, window, cx).into_any_element()
}

/// A preference that is on or off.
pub(super) struct Toggle {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// The switch's name, where it is not the row's title.
    pub name: Option<&'static str>,
    /// What the button beside the title says; None for a row that never has one.
    pub reset: Option<&'static str>,
    pub on: fn(&mut Preferences) -> &mut bool,
}

pub(super) fn toggle(toggle: Toggle, read_only: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let Toggle { id, title, description, name, reset, on } = toggle;
    let value = *on(&mut prefs::get(cx).clone());
    let default = *on(&mut Preferences::default());
    let title = tr(title, cx);
    let switch = Switch::new("switch", value).name(name.map_or(title.clone(), |name| tr(name, cx))).disabled(read_only).on_change(move |next, _, cx| prefs::change(cx, |prefs| *on(prefs) = next));
    let row = Row::new(title.clone()).id(id).description(tr(description, cx)).control(guard(read_only, title, switch, window, cx));
    match reset.filter(|_| value != default && !read_only) {
        Some(label) => row.reset(tr(label, cx), move |_, cx| prefs::change(cx, |prefs| *on(prefs) = default)),
        None => row,
    }
    .into_any_element()
}

/// One of a few values.
pub(super) fn select<T: Copy + PartialEq + 'static>(name: SharedString, value: T, options: Vec<(T, SharedString)>, read_only: bool, change: impl Fn(T, &mut App) + 'static) -> Select {
    let values: Rc<Vec<T>> = Rc::new(options.iter().map(|(value, _)| *value).collect());
    let at = values.iter().position(|other| *other == value).map_or(SharedString::default(), |at| at.to_string().into());
    Select::new("select", name, at)
        .options(options.into_iter().enumerate().map(|(at, (_, label))| Choice::new(at.to_string(), label)))
        .disabled(read_only)
        .on_change(move |at, _, cx| {
            if let Some(value) = at.parse().ok().and_then(|at: usize| values.get(at)) {
                change(*value, cx);
            }
        })
        .w_auto()
}

/// `select` as wide as the row's other controls.
pub(super) fn combo<T: Copy + PartialEq + 'static>(name: SharedString, value: T, options: Vec<(T, SharedString)>, read_only: bool, change: impl Fn(T, &mut App) + 'static) -> Combo {
    Combo(select(name, value, options, read_only, change))
}

/// Puts the page's own rows back to what the app ships with; what the sidebar's hold, once its area has them.
pub(super) fn restore_defaults(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut changed: Vec<&'static str> = prefs::changed(prefs::get(cx));
    let sidebar = super::sidebar::changed(cx);
    changed.extend(sidebar.iter().copied());
    changed.extend((super::chat::open_target(cx) != super::chat::OpenTarget::default()).then_some("Open subagents and side chats in"));
    let label = tr("Restore device defaults", cx);
    let (over, strong, muted) = (look(cx).surface_muted, look(cx).foreground, look(cx).text_muted);
    let names = changed.iter().map(|name| tr(name, cx).to_string()).collect::<Vec<_>>().join(", ");
    let words = tr_with("This will reset: {settings}.", &[("settings", &names)], cx);
    let trigger =
        move |label: SharedString, button: gpui_kit::base::Button| text(button, 500, 12., 16.).h(px(28.)).gap(px(6.)).px(px(8.)).text_color(muted).child(icon("rotate-ccw", 14.)).child(label);
    if changed.is_empty() {
        return trigger(label.clone(), press("restore", label, radius::MD, 1., window, cx)).disabled(true).opacity(0.5).into_any_element();
    }
    Popover::new("restore defaults")
        .align(Align::End)
        .w(px(288.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .trigger(move |open| {
            let button = gpui_kit::base::Button::new("restore").track_focus(&open.focus).accessibility_label(label.clone()).rounded(radius::MD).cursor_pointer();
            trigger(label, button).hover(move |style| style.bg(over).text_color(strong))
        })
        .content(move |popup, _, cx| {
            let (close, done) = (closes(popup), closes(popup));
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(text(div(), 500, 14., 20.).child(tr("Restore default settings?", cx)))
                .child(text(div(), 400, 12., 16.).text_color(look(cx).text_muted).child(words))
                .child(div().flex().justify_end().gap(px(8.)).pt(px(4.)).child(Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Cancel", cx)).on_click(close)).child(
                    Button::new("restore all").size_of(Size::Sm).label(tr("Restore defaults", cx)).on_click(move |event, window, cx| {
                        done(event, window, cx);
                        prefs::change(cx, prefs::restore);
                        storage::remove(super::chat::OPEN_TARGET_KEY, cx);
                        super::sidebar::restore(cx);
                    }),
                ))
        })
        .into_any_element()
}
