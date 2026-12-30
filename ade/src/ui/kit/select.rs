//! `@rokartur/ui/select`: a control with one of a few values, and the list of them it opens.
//!
//! ```ignore
//! Select::new("theme", "Theme", theme.name())
//!     .options([Choice::new("system", "System"), Choice::new("dark", "Dark")])
//!     .on_change(move |value, window, cx| …)
//!     .w_auto().gap(px(4.)).px(px(8.))
//! ```

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::TestSupportExt as _;
use gpui_kit::base::{ElementExt as _, ScrollbarAxis};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, Entity, InspectedPart, Keystroke, MouseMoveEvent, PathBuilder, Pixels, Role, ScrollHandle, SharedString, StyleRefinement, Task, TextRun, Window, canvas, div,
    point, px, transparent_black,
};

use super::dropdown_menu::chevron;
use super::menu::Typing;
use super::overlay::{Align, Anchored, Floating, Initial, Kind, Motion, Opens, Place, Popup, Pose, Side, Start, dragged, ease_enter};
use super::scroll_area::{Kind as Bars, Scrollbars};
use super::{focus_ring, focus_visible, motion};
use crate::look::page::length;
use crate::look::{duration, look, radius, raised, text};
use crate::ui::icons::icon;
use crate::ui::popup;

/// A value to choose.
pub struct Choice {
    pub(super) value: SharedString,
    pub(super) label: SharedString,
    pub(super) disabled: bool,
    pub(super) keywords: Vec<SharedString>,
    pub(super) row: Option<AnyElement>,
    pub(super) group: Option<SharedString>,
}

impl Choice {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Choice {
        Choice { value: value.into(), label: label.into(), disabled: false, keywords: Vec::new(), row: None, group: None }
    }

    pub fn disabled(mut self, disabled: bool) -> Choice {
        self.disabled = disabled;
        self
    }

    /// A combobox finds it by these too.
    pub fn keywords(mut self, words: impl IntoIterator<Item = impl Into<SharedString>>) -> Choice {
        self.keywords.extend(words.into_iter().map(Into::into));
        self
    }

    /// What its row shows in place of the label.
    pub fn row(mut self, row: impl IntoElement) -> Choice {
        self.row = Some(row.into_any_element());
        self
    }

    /// Starts a group with it, under this heading.
    pub fn group(mut self, heading: impl Into<SharedString>) -> Choice {
        self.group = Some(heading.into());
        self
    }
}

/// What the page's style gives a `<select>` beside its words.
#[derive(Clone, Copy)]
struct Native {
    padding: f32,
    border: f32,
}

type Change = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The style methods write over the control; [`Select::list_style`] over the list.
#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    label: SharedString,
    label_shown: bool,
    description: Option<SharedString>,
    described_by: Option<SharedString>,
    placeholder: Option<SharedString>,
    value: SharedString,
    options: Vec<Choice>,
    shown: Option<AnyElement>,
    disabled: bool,
    native: Option<Native>,
    change: Option<Change>,
    style: StyleRefinement,
    list: StyleRefinement,
}

impl Select {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Select {
        Select {
            id: id.into(),
            label: label.into(),
            label_shown: false,
            description: None,
            described_by: None,
            placeholder: None,
            value: value.into(),
            options: Vec::new(),
            shown: None,
            disabled: false,
            native: None,
            change: None,
            style: StyleRefinement::default(),
            list: StyleRefinement::default(),
        }
    }

    pub fn options(mut self, options: impl IntoIterator<Item = Choice>) -> Select {
        self.options.extend(options);
        self
    }

    pub fn on_change(mut self, change: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Select {
        self.change = Some(Rc::new(change));
        self
    }

    /// Shows its label over it; without this only a screen reader hears it.
    pub fn labelled(mut self) -> Select {
        self.label_shown = true;
        self
    }

    /// A line under it that explains it.
    pub fn description(mut self, text: impl Into<SharedString>) -> Select {
        self.description = Some(text.into());
        self
    }

    /// What a line elsewhere says of it, for a screen reader: `aria-describedby`.
    pub fn described_by(mut self, text: impl Into<SharedString>) -> Select {
        self.described_by = Some(text.into());
        self
    }

    /// What it shows with an empty value: "Select an option".
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Select {
        self.placeholder = Some(text.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Select {
        self.disabled = disabled;
        self
    }

    /// Looks as a page's own `<select>` with a border does: on the ground, as wide as its widest option, and with the
    /// small arrow of the system at its edge.
    pub fn native(mut self) -> Select {
        self.native = Some(Native { padding: 8., border: 1. });
        self
    }

    /// Looks as a page's `<select>` without a style: its words and the arrow, in the font its caller gives it.
    pub fn bare(mut self) -> Select {
        self.native = Some(Native { padding: 0., border: 0. });
        self
    }

    /// As [`Select::bare`], with this much room beside its words and its arrow.
    pub fn padded(mut self, padding: f32) -> Select {
        self.native = Some(Native { padding, border: 0. });
        self
    }
}

impl Styled for Select {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What the keys work with, kept from the last frame.
#[derive(Clone)]
struct Row {
    value: SharedString,
    label: SharedString,
    disabled: bool,
}

struct State {
    session: usize,
    rows: Rc<Vec<Row>>,
    value: SharedString,
    change: Option<Change>,
    row: Option<usize>,
    typing: Typing,
    scroll: ScrollHandle,
    /// The row to bring into view once the list is laid out.
    reveal: bool,
    /// The way the shown value rolls: down the list or up.
    direction: f32,
    /// The words of the value that is shown and of the one before, and whether they stand for no value.
    words: [(SharedString, bool); 2],
    /// Whether the last frame had the arrows, up and down.
    arrows: (bool, bool),
    rolling: Option<Task<()>>,
}

impl State {
    fn chosen(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.value == self.value)
    }

    fn enabled(&self, last: bool) -> Option<usize> {
        let mut rows = (0..self.rows.len()).filter(|row| !self.rows[*row].disabled);
        if last { rows.next_back() } else { rows.next() }
    }

    fn step(&self, by: isize) -> Option<usize> {
        let rows: Vec<usize> = (0..self.rows.len()).filter(|row| !self.rows[*row].disabled).collect();
        let last = rows.len().checked_sub(1)?;
        let here = rows.iter().position(|row| Some(*row) == self.row);
        let next = here.map_or(if by > 0 { 0 } else { last }, |here| here.saturating_add_signed(by).min(last));
        rows.get(next).copied()
    }

    fn find(&mut self, letter: &str, from: Option<usize>, cx: &App) -> Option<usize> {
        let rows: Vec<usize> = (0..self.rows.len()).filter(|row| !self.rows[*row].disabled).collect();
        let names: Vec<SharedString> = rows.iter().map(|row| self.rows[*row].label.clone()).collect();
        let current = rows.iter().position(|row| Some(*row) == from);
        self.typing.find(letter, &names, current, cx.background_executor().now()).map(|found| rows[found])
    }
}

fn choose(state: &Entity<State>, popup: &Entity<Popup>, row: usize, window: &mut Window, cx: &mut App) {
    let this = state.read(cx);
    let Some(chosen) = this.rows.get(row).filter(|row| !row.disabled).cloned() else { return };
    let change = this.change.clone().filter(|_| this.value != chosen.value);
    Popup::close(popup, window, cx);
    if let Some(change) = change {
        change(&chosen.value, window, cx);
    }
}

fn highlight(state: &Entity<State>, row: Option<usize>, cx: &mut App) {
    if row.is_some() {
        state.update(cx, |state, cx| {
            (state.row, state.reveal) = (row, true);
            cx.notify();
        });
    }
}

/// A page of the list, in rows.
const PAGE: isize = 10;

/// The keys while the list is open. It has them all, so that nothing under it hears them.
fn key(state: &Entity<State>, popup: &Entity<Popup>, stroke: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
    let this = state.read(cx);
    let (row, typing) = (this.row, this.typing.active(cx.background_executor().now()));
    if stroke.modifiers.platform || stroke.modifiers.control {
        return false;
    }
    let to = match stroke.key.as_str() {
        "up" if stroke.modifiers.alt => {
            if let Some(row) = row {
                choose(state, popup, row, window, cx);
            }
            return true;
        }
        "down" => this.step(1),
        "up" => this.step(-1),
        "pagedown" => this.step(PAGE),
        "pageup" => this.step(-PAGE),
        "home" => this.enabled(false),
        "end" => this.enabled(true),
        "escape" | "tab" => {
            Popup::close(popup, window, cx);
            return true;
        }
        "enter" => {
            if let Some(row) = row {
                choose(state, popup, row, window, cx);
            }
            return true;
        }
        "space" if !typing => {
            if let Some(row) = row {
                choose(state, popup, row, window, cx);
            }
            return true;
        }
        _ => letter(stroke).and_then(|letter| state.update(cx, |state, cx| state.find(&letter, row, cx))),
    };
    highlight(state, to, cx);
    true
}

fn letter(stroke: &Keystroke) -> Option<String> {
    let letter = stroke.key_char.clone().or_else(|| (stroke.key == "space").then(|| " ".into()));
    letter.filter(|letter| letter.chars().count() == 1 && !letter.chars().all(char::is_control))
}

const MOTION: Motion = Motion { enter: duration::STANDARD, exit: duration::INSTANT, slide: duration::STANDARD, from: 6., to: 3., grow: duration::STANDARD, small: 0.97, shrunk: 0.98 };

/// What Blink itself keeps before and after the words of a `<select>`, the arrow's room among it.
const NATIVE: (f32, f32) = (4., 12.);

/// The style of a page's own `<select>`, under what its caller writes over it.
fn native(of: Native, options: &[Choice], placeholder: Option<&SharedString>, own: &StyleRefinement, window: &mut Window, cx: &mut App) -> StyleRefinement {
    let (before, after) = (length(NATIVE.0), length(NATIVE.1));
    let font = gpui_kit::Font { weight: Default::default(), ..window.text_style().font() };
    let run = TextRun { len: 0, font, color: Default::default(), background_color: None, underline: None, strikethrough: None };
    let labels = options.iter().map(|choice| &choice.label).chain(placeholder);
    let size = own.text.font_size.map_or(px(14.), |size| size.to_pixels(window.rem_size()));
    let widest = labels.map(|label| f32::from(window.text_system().shape_line(label.clone(), size, &[TextRun { len: label.len(), ..run.clone() }], None).width)).fold(0., f32::max);
    // Blink gives it whole device pixels.
    let width = (widest * 2.).ceil() / 2. + before + after + 2. * (of.padding + of.border);
    let style = StyleRefinement::default()
        .w(px(width))
        .flex_none()
        .h(px(32.))
        .min_h(px(32.))
        .pl(px(of.padding + before))
        .pr(px(of.padding + after))
        .border(px(of.border))
        .border_color(look(cx).border)
        .rounded(radius::LG)
        .bg(transparent_black());
    let mut style = style;
    style.refine(own);
    // Its line is as high as its font asks, whatever the page says.
    let (system, font) = (window.text_system(), window.text_system().resolve_font(&run.font));
    let line = f32::from(system.ascent(font, size)).round() + f32::from(system.descent(font, size)).abs().round();
    style.line_height(px(line))
}

/// The arrow of a `<select>`, over the room `native` keeps for it.
fn arrow(cx: &App) -> impl IntoElement + use<> {
    let color = look(cx).foreground;
    let px = |side: f32| px(length(side));
    let draw = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let mut path = PathBuilder::stroke(px(1.));
        let middle = bounds.center();
        path.move_to(point(bounds.left(), middle.y - px(2.)));
        path.line_to(point(middle.x, middle.y + px(2.)));
        path.line_to(point(bounds.right(), middle.y - px(2.)));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), draw).absolute().right(px(1.5)).top_0().bottom_0().w(px(8.))
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let own = if let Some(of) = self.native { native(of, &self.options, self.placeholder.as_ref(), &self.style, window, cx) } else { self.style };
        let part = |name: &str| ElementId::NamedChild(Arc::new(self.id.clone()), name.to_string().into());
        let popup = Popup::of(self.id.clone(), Kind::Menu, window, cx);
        let state = window.use_keyed_state(part("select"), cx, |_, _| State {
            session: 0,
            rows: Rc::default(),
            value: self.value.clone(),
            change: None,
            row: None,
            typing: Typing::default(),
            scroll: ScrollHandle::new(),
            reveal: false,
            direction: 1.,
            words: Default::default(),
            arrows: (false, false),
            rolling: None,
        });
        Popup::sync(&popup, None, None, Initial::Panel, window, cx);
        let rows: Vec<Row> = self.options.iter().map(|choice| Row { value: choice.value.clone(), label: choice.label.clone(), disabled: choice.disabled }).collect();
        let chosen = rows.iter().find(|row| row.value == self.value).map(|row| row.label.clone());
        let (session, start) = (popup.read(cx).session, popup.read(cx).start);
        state.update(cx, |state, _| {
            (state.rows, state.change) = (Rc::new(rows), self.change);
            if state.value != self.value {
                let before = state.chosen();
                state.value = self.value.clone();
                state.direction = if state.chosen() > before { 1. } else { -1. };
                state.words.swap(0, 1);
            }
            if state.session != session {
                (state.session, state.reveal, state.typing) = (session, true, Typing::default());
                state.row = state.chosen().or_else(|| state.enabled(start == Start::Last));
            }
        });
        let keys = (state.downgrade(), popup.downgrade());
        popup.update(cx, |this, _| {
            this.key = Some(Rc::new(move |stroke, window, cx| match (keys.0.upgrade(), keys.1.upgrade()) {
                (Some(state), Some(popup)) => key(&state, &popup, stroke, window, cx),
                _ => false,
            }));
        });
        let this = popup.read(cx);
        let (open, focus, at) = (this.is_open(), this.trigger.clone(), this.at.clone());
        let control = control(
            &self.id,
            self.label.clone(),
            &self.value,
            chosen,
            self.placeholder,
            self.shown,
            self.disabled,
            self.native.is_some(),
            self.description.clone().or(self.described_by),
            open,
            &focus,
            &own,
            &state,
            window,
            cx,
        );
        let floating = MOTION.sample_along(ease_enter(), ease_enter(), &self.id, open, window, cx).map(|Pose { opacity, shift, scale }| {
            let (state, popup, options, style) = (state.clone(), popup.clone(), self.options, self.list);
            Floating {
                at: at.clone(),
                place: Place { side: Side::Bottom, align: Align::Start, offset: 4., align_offset: 0., padding: 12., corner: false },
                popup: popup.clone(),
                depth: 0,
                shift,
                scale,
                leaves: false,
                build: Some(Box::new(move |anchor, window, cx| list(&state, &popup, options, style, anchor, opacity, window, cx))),
            }
        });
        let opens = if self.disabled { Opens::Never } else { Opens::Press };
        let muted = look(cx).text_muted;
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(6.))
            .when(self.label_shown, |select| select.child(text(div(), 500, 14., 20.).id(part("label")).on_click(move |_, window, cx| focus.focus(window, cx)).child(self.label)))
            .child(Anchored { id: None, child: control, popup, opens, at, floating, over: None })
            .children(self.description.map(|line| text(div(), 400, 12., 16.).text_color(muted).child(line)))
    }
}

#[allow(clippy::too_many_arguments)]
fn control(
    id: &ElementId,
    label: SharedString,
    value: &SharedString,
    chosen: Option<SharedString>,
    placeholder: Option<SharedString>,
    shown: Option<AnyElement>,
    disabled: bool,
    native: bool,
    says: Option<SharedString>,
    open: bool,
    focus: &gpui_kit::FocusHandle,
    style: &StyleRefinement,
    state: &Entity<State>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let turned = chevron(id, 16., open, window, cx);
    let placeholder = placeholder.unwrap_or_else(|| crate::i18n::tr("Select an option", cx));
    // A new value rolls in from the side of the list it is on, and the old one out to the other.
    let rolls = motion::swapped(ElementId::NamedChild(Arc::new(id.clone()), "value".into()), value, duration::STANDARD, window, cx);
    let ring = focus_visible(focus, window);
    let look = look(cx);
    let (strong, muted, back, pressed) = (look.border_strong, look.text_muted, look.surface_muted, look.surface_pressed);
    let corners = style.corner_radii.top_left.map_or(radius::CONTROL.into(), |corner| corner.to_pixels(window.rem_size()));
    let border = match (ring, open) {
        (_, true) => strong,
        (true, _) => look.ring,
        _ => transparent_black(),
    };
    // A page's own `select` shows the choice that has no value.
    let empty = value.is_empty() && !(native && chosen.is_some());
    let line = if empty { placeholder } else { chosen.unwrap_or_default() };
    let (direction, before) = state.update(cx, |state, _| {
        state.words[0] = (line.clone(), empty);
        (state.direction, state.words[1].clone())
    });
    let look = crate::look::look(cx);
    let keys = state.clone();
    let mut control = text(div().id(id.clone()), 400, 14., 20.)
        .role(Role::ComboBox)
        .aria_label(label)
        .aria_expanded(open)
        .aria_disabled(disabled)
        .aria_value(line.clone())
        .when_some(says, |control, says| control.aria_description(says))
        .data("value", value)
        .track_focus(&focus.clone().tab_stop(!disabled))
        .relative()
        .flex()
        .min_h(px(32.))
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .rounded(radius::CONTROL)
        .border_1()
        .border_color(border)
        .bg(if open { back } else { look.control_surface })
        .px(px(12.))
        .whitespace_nowrap()
        .text_color(look.foreground)
        .transition_colors(duration::FAST)
        .when(disabled, |control| control.aria_disabled(true).opacity(0.45));
    control.style().refine(style);
    control
        .when(!disabled, |control| {
            control
                .cursor_pointer()
                .when(!open && !ring && !native, |control| control.hover(move |style| style.border_color(strong).bg(back)))
                .when(!open && ring && !native, |control| control.hover(move |style| style.bg(back)))
                .active(move |style| style.border_color(strong).bg(pressed))
                .on_key_down(move |event, window, cx| closed_key(&keys, &event.keystroke, window, cx))
        })
        .child(match shown {
            Some(shown) => div().flex_1().min_w_0().child(shown),
            None => {
                let words = |(line, empty): (SharedString, bool)| div().w_full().truncate().when(empty, |line| line.text_color(muted)).child(line);
                let come = rolls.as_ref().map_or(1., |(_, elapsed)| motion::along(*elapsed, duration::STANDARD, motion::ENTER));
                let gone = rolls.filter(|(_, elapsed)| *elapsed < duration::FAST).map(|(_, elapsed)| motion::along(elapsed, duration::FAST, motion::STANDARD));
                let old = gone.map(|gone| words(before).absolute().top_0().left_0().translate(px(0.), px(-direction * 0.3 * 14. * gone)).fade_blurred(1. - gone, px(motion::SUBTLE * gone)));
                let new = words((line, empty)).translate(px(0.), px(direction * 0.35 * 14. * (1. - come))).fade_blurred(come, px(motion::SOFT * (1. - come)));
                div().relative().flex_1().min_w_0().child(new).children(old)
            }
        })
        .map(|control| if native { control.child(arrow(cx)) } else { control.child(div().flex_none().text_color(muted).child(turned)) })
        .when(ring, |control| control.child(focus_ring(corners, 1., 1., cx)))
        .when(cfg!(debug_assertions) && !open, |control| control.child(told(state)))
        .test_support()
        .into_any_element()
}

/// Tells the end to end tests what a closed control would offer, as a page's `select` has its options.
fn told(state: &Entity<State>) -> impl IntoElement {
    let state = state.downgrade();
    let tell = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let Some(state) = state.upgrade().filter(|_| window.is_inspected()) else { return };
        for row in state.read(cx).rows.iter() {
            let data = vec![("tag", "option".into()), ("value", row.value.to_string()), ("label", row.label.to_string())];
            window.inspects_part(InspectedPart { data, bounds, ..Default::default() }, |_| {});
        }
    };
    canvas(tell, |_, (), _, _| {}).absolute().size_0()
}

/// Letters typed on the closed control change its value without opening the list.
fn closed_key(state: &Entity<State>, stroke: &Keystroke, window: &mut Window, cx: &mut App) {
    if stroke.modifiers.platform || stroke.modifiers.control || stroke.modifiers.alt {
        return;
    }
    let Some(letter) = letter(stroke) else { return };
    let from = state.read(cx).chosen();
    let found = state.update(cx, |state, cx| state.find(&letter, from, cx));
    let this = state.read(cx);
    if let Some((row, change)) = found.and_then(|row| this.rows.get(row)).cloned().filter(|row| row.value != this.value).zip(this.change.clone()) {
        change(&row.value, window, cx);
    }
    cx.stop_propagation();
}

#[allow(clippy::too_many_arguments)]
fn list(state: &Entity<State>, menu: &Entity<Popup>, options: Vec<Choice>, style: StyleRefinement, anchor: Bounds<Pixels>, opacity: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = look(cx);
    let (border, foreground, muted, lit) = (colors.border, colors.foreground, colors.text_muted, colors.surface_muted);
    let this = state.read(cx);
    let (scroll, row, value) = (this.scroll.clone(), this.row, this.value.clone());
    if this.reveal {
        if let Some(row) = row {
            scroll.scroll_to_item(row);
        }
        state.update(cx, |state, _| state.reveal = false);
    }
    // The mark of the chosen row comes after its list.
    let marks = |index: usize, window: &mut Window, cx: &mut App| {
        let elapsed = motion::entering(("chosen", index), false, WAITS + duration::STANDARD, window, cx);
        let come = motion::along(elapsed.saturating_sub(WAITS), duration::STANDARD, motion::ENTER);
        let mark = div().scale(0.6 + 0.4 * come).fade_blurred(come, px(motion::SUBTLE * (1. - come))).child(icon("check", length(16.)));
        div().absolute().right(px(10.)).top_0().bottom_0().flex().items_center().child(mark)
    };
    let rows = options.into_iter().enumerate().map(|(index, mut choice)| {
        let heading = choice.group.take();
        let (moved, released, clicked) = (state.downgrade(), (state.clone(), menu.clone()), (state.clone(), menu.clone()));
        let chosen = choice.value == value;
        let disabled = choice.disabled;
        text(div().id(("option", index)), 400, 14., 20.)
            .role(Role::ListBoxOption)
            .data("value", &choice.value)
            .aria_label(choice.label.clone())
            .data("value", &choice.value)
            .aria_selected(chosen)
            .relative()
            .flex()
            .flex_none()
            .min_h(px(32.))
            .items_center()
            .rounded(radius::CONTROL)
            .pl(px(10.))
            .pr(px(32.))
            .whitespace_nowrap()
            .transition_colors(duration::INSTANT)
            .when(row == Some(index), |option| option.bg(lit))
            .when(disabled, |option| option.aria_disabled(true).opacity(0.45))
            .when(!disabled, |option| {
                option
                    .cursor_pointer()
                    .on_mouse_move(move |_: &MouseMoveEvent, _, cx| {
                        let _ = moved.update(cx, |state, cx| {
                            if state.row != Some(index) {
                                state.row = Some(index);
                                cx.notify();
                            }
                        });
                    })
                    .on_mouse_up(gpui_kit::MouseButton::Left, move |event, window, cx| {
                        if released.1.read(cx).pressed.is_some_and(|pressed| dragged(pressed, event.position)) {
                            choose(&released.0, &released.1, index, window, cx);
                        }
                    })
                    .on_click(move |_, window, cx| choose(&clicked.0, &clicked.1, index, window, cx))
            })
            .map(|option| match choice.row {
                Some(row) => option.child(row),
                None => option.child(div().min_w_0().truncate().child(choice.label)),
            })
            .children(chosen.then(|| marks(index, window, cx)))
            .map(|option| match heading {
                // Both are one child of the list, so that a row keeps its place among them.
                Some(heading) => div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .child(text(div(), 400, 12., 16.).px(px(10.)).pt(px(6.)).pb(px(4.)).text_color(muted).child(heading))
                    .child(option.test_support())
                    .into_any_element(),
                None => option.test_support().into_any_element(),
            })
    });
    let rows: Vec<AnyElement> = rows.collect();
    let mut panel = text(popup(cx), 400, 14., 20.)
        .id("options")
        .role(Role::ListBox)
        .key_context("Select")
        .track_focus(&menu.read(cx).panel)
        .relative()
        .flex()
        .flex_col()
        .max_h(px(320.))
        .min_w(anchor.size.width)
        .max_w(px(352.))
        .overflow_hidden()
        .rounded(radius::PANEL)
        .border_1()
        .border_color(border)
        .map(|panel| crate::look::glass(panel, cx))
        .p(px(4.))
        .text_color(foreground)
        .shadow(raised())
        .fade(opacity);
    panel.style().refine(&style);
    let arrow = |up: bool| {
        let (state, scroll) = (state.downgrade(), scroll.clone());
        div()
            .id(if up { "up" } else { "down" })
            // 24 px in the page's style, of which a full list leaves the icon's.
            .flex_none()
            .h(px(ARROW))
            .flex()
            .items_center()
            .justify_center()
            .text_color(muted)
            .child(icon(if up { "chevron-up" } else { "chevron-down" }, length(16.)))
            .on_hover(move |inside, window, cx| {
                let scroll = scroll.clone();
                let _ = state.update(cx, |state, cx| {
                    state.rolling = inside.then(|| {
                        cx.spawn_in(window, async move |state, cx| {
                            loop {
                                cx.background_executor().timer(FRAME).await;
                                let more = state.update(cx, |_, cx| {
                                    let (at, most) = (scroll.offset(), scroll.max_offset().y);
                                    let to = (at.y + px(if up { 8. } else { -8. })).clamp(-most, px(0.));
                                    scroll.set_offset(point(at.x, to));
                                    cx.notify();
                                    to != at.y
                                });
                                if !matches!(more, Ok(true)) {
                                    break;
                                }
                            }
                        })
                    });
                });
            })
    };
    // Which way there is more is known from the last frame; the first one asks for another.
    let (offset, most) = (scroll.offset().y, scroll.max_offset().y);
    // An arrow that comes now takes its room from the list, which then has more below than was measured.
    let up = offset < px(0.);
    let had = state.read(cx).arrows;
    let down = offset > -most - if up && !had.0 && had.1 { px(ARROW) } else { px(0.) };
    state.update(cx, |state, _| state.arrows = (up, down));
    let edge = |arrow: bool| px(if arrow { 4. + ARROW } else { 4. });
    let bars = div().absolute().left(px(4.)).right(px(4.)).top(edge(up)).bottom(edge(down)).child(Scrollbars::new("bars", &scroll, ScrollbarAxis::Vertical, Bars::System));
    let measured = (state.downgrade(), scroll.clone());
    panel
        .when(up, |panel| panel.child(arrow(true)))
        .child(div().id("rows").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().track_scroll(&scroll).children(rows).on_prepaint(move |_, _, cx| {
            if measured.1.max_offset().y != most {
                let state = measured.0.clone();
                cx.defer(move |cx| {
                    let _ = state.update(cx, |_, cx| cx.notify());
                });
            }
        }))
        .when(down, |panel| panel.child(arrow(false)))
        .child(bars)
        .into_any_element()
}

/// How long the mark of the chosen row waits.
const WAITS: Duration = Duration::from_millis(40);
const ARROW: f32 = 16.;

/// How often a list scrolls under the pointer resting on its arrow, 8 px at a time.
const FRAME: Duration = Duration::from_millis(16);
