//! `@rokartur/ui/combobox`: a field that finds one of many values by its name.
//!
//! ```ignore
//! Combobox::new("command", "Command", chosen)
//!     .options(COMMANDS.iter().map(|command| Choice::new(command.id, command.title).keywords([command.id])))
//!     .on_change(move |value, window, cx| …)
//!     .w(px(256.))
//! ```

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::motion::{Spring, Transition, spring};
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, ElementId, Entity, Focusable as _, Pixels, Role, ScrollHandle, SharedString, StyleRefinement, Subscription, WeakEntity, Window, div, px, transparent_black};

use super::dropdown_menu::chevron;
use super::focus_ring;
use super::input::InputState;
use super::overlay::{Align, Anchored, Floating, Initial, Kind, Motion, Opens, Place, Popup, Side, arrive, ease_enter};
pub use super::select::Choice;
use crate::i18n::tr;
use crate::look::{duration, look, radius, raised, text};
use crate::ui::icons::icon;

type Change = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The style methods write over the whole of it, as a rule its width.
#[derive(IntoElement)]
pub struct Combobox {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    options: Vec<Choice>,
    placeholder: Option<SharedString>,
    disabled: bool,
    ready: bool,
    change: Option<Change>,
    style: StyleRefinement,
}

impl Combobox {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Combobox {
        Combobox {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            options: Vec::new(),
            placeholder: None,
            disabled: false,
            ready: false,
            change: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn options(mut self, options: impl IntoIterator<Item = Choice>) -> Combobox {
        self.options.extend(options);
        self
    }

    pub fn on_change(mut self, change: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Combobox {
        self.change = Some(Rc::new(change));
        self
    }

    /// What it shows with an empty value: "Search or select…".
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Combobox {
        self.placeholder = Some(text.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Combobox {
        self.disabled = disabled;
        self
    }

    /// Takes the focus as it first appears, and so opens its list.
    pub fn auto_focus(mut self) -> Combobox {
        self.ready = true;
        self
    }
}

impl Styled for Combobox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

struct State {
    input: Entity<InputState>,
    popup: Entity<Popup>,
    focused: bool,
    /// The rows that answer the query: their value, and whether they are off.
    rows: Vec<(SharedString, bool)>,
    row: Option<usize>,
    value: SharedString,
    /// Counts the values it has had.
    turn: usize,
    change: Option<Change>,
    disabled: bool,
    scroll: ScrollHandle,
    _heard: [Subscription; 2],
}

impl State {
    fn new(popup: Entity<Popup>, id: ElementId, value: SharedString, window: &mut Window, cx: &mut App) -> Entity<State> {
        let input = window.use_keyed_state(id.clone(), cx, |window, cx| InputState::new(window, cx)).clone();
        cx.new(|cx| {
            let this: WeakEntity<State> = cx.weak_entity();
            let keys = cx.intercept_keystrokes({
                let this = this.clone();
                move |event, window, cx| {
                    let Some(state) = this.upgrade() else { return };
                    let input = state.read(cx).input.read(cx);
                    if input.focus_handle(cx).is_focused(window) && !input.is_composing() && !event.keystroke.modifiers.modified() && key(&state, &event.keystroke.key, window, cx) {
                        cx.stop_propagation();
                    }
                }
            });
            let text = window.subscribe(&input, cx, move |_, event: &kit::InputEvent, window, cx| {
                let kit::InputEvent::Change = event else { return };
                if let Some(state) = this.upgrade() {
                    let popup = state.update(cx, |state, cx| {
                        state.row = None;
                        cx.notify();
                        state.popup.clone()
                    });
                    Popup::ask(&popup, true, window, cx);
                }
            });
            State {
                input: input.clone(),
                popup,
                focused: false,
                rows: Vec::new(),
                row: None,
                value,
                turn: 0,
                change: None,
                disabled: false,
                scroll: ScrollHandle::new(),
                _heard: [keys, text],
            }
        })
    }

    /// The next row that is on, around the ends of the list.
    fn step(&self, down: bool) -> Option<usize> {
        let rows: Vec<usize> = (0..self.rows.len()).filter(|row| !self.rows[*row].1).collect();
        let here = rows.iter().position(|row| Some(*row) == self.row);
        let next = match (here, down) {
            (None, true) => 0,
            (Some(here), true) => (here + 1) % rows.len(),
            (None | Some(0), false) => rows.len().checked_sub(1)?,
            (Some(here), false) => here - 1,
        };
        rows.get(next).copied()
    }
}

/// Opens the list with every value in it.
fn open(state: &Entity<State>, window: &mut Window, cx: &mut App) {
    let this = state.read(cx);
    if this.disabled {
        return;
    }
    let (popup, input) = (this.popup.clone(), this.input.clone());
    input.update(cx, |input, cx| input.set_value("", window, cx));
    state.update(cx, |state, cx| {
        state.row = None;
        cx.notify();
    });
    Popup::ask(&popup, true, window, cx);
}

fn choose(state: &Entity<State>, row: usize, window: &mut Window, cx: &mut App) {
    let this = state.read(cx);
    let Some((value, false)) = this.rows.get(row).cloned() else { return };
    let (popup, input, change) = (this.popup.clone(), this.input.clone(), this.change.clone());
    Popup::close(&popup, window, cx);
    input.focus_handle(cx).focus(window, cx);
    if let Some(change) = change {
        change(&value, window, cx);
    }
}

fn key(state: &Entity<State>, key: &str, window: &mut Window, cx: &mut App) -> bool {
    let this = state.read(cx);
    let shown = this.popup.read(cx).is_open();
    match key {
        "up" | "down" if !shown => open(state, window, cx),
        "up" | "down" => {
            if let Some(row) = this.step(key == "down") {
                this.scroll.scroll_to_item(row);
                mark(state, row, cx);
            }
        }
        "enter" if shown && this.row.is_some() => choose(state, this.row.unwrap_or_default(), window, cx),
        _ => return false,
    }
    true
}

fn mark(state: &Entity<State>, row: usize, cx: &mut App) {
    state.update(cx, |state, cx| {
        if state.row != Some(row) {
            state.row = Some(row);
            cx.notify();
        }
    });
}

const MOTION: Motion = Motion { enter: duration::FAST, exit: duration::INSTANT, slide: duration::CONSIDERED, from: 6., to: 4. };
/// `spring.smooth`, whose `visualDuration` is five sixths of the time a spring here is given.
const SMOOTH: Spring = Spring::new(duration::CONSIDERED).with_epsilon(0.1);
const ROW: f32 = 32.;

impl RenderOnce for Combobox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let part = |name: &str| ElementId::NamedChild(Arc::new(self.id.clone()), name.to_string().into());
        let popup = Popup::of(self.id.clone(), Kind::Popover, window, cx);
        popup.update(cx, |popup, _| popup.loose = true);
        Popup::sync(&popup, None, None, Initial::None, window, cx);
        let kept = window.use_keyed_state(part("state"), cx, |_, _| None::<Entity<State>>);
        let state = match kept.read(cx).clone() {
            Some(state) => state,
            None => {
                let state = State::new(popup.clone(), part("text"), self.value.clone(), window, cx);
                kept.update(cx, |kept, _| *kept = Some(state.clone()));
                if self.ready {
                    let focus = state.read(cx).input.focus_handle(cx);
                    window.defer(cx, move |window, cx| focus.focus(window, cx));
                }
                state
            }
        };
        let open = popup.read(cx).is_open();
        let chosen = self.options.iter().find(|choice| choice.value == self.value).map(|choice| choice.label.clone());
        // Only an open list shrinks: a closing one has all of its rows again.
        let input = state.read(cx).input.clone();
        let query = if open { input.read(cx).value() } else { SharedString::default() };
        let wanted = query.trim().to_lowercase();
        let options: Vec<Choice> = self
            .options
            .into_iter()
            .filter(|choice| wanted.is_empty() || std::iter::once(&choice.label).chain(&choice.keywords).any(|word| word.to_lowercase().contains(&wanted)))
            .collect();
        state.update(cx, |state, _| {
            state.rows = options.iter().map(|choice| (choice.value.clone(), choice.disabled)).collect();
            state.turn += usize::from(state.value != self.value);
            (state.value, state.change, state.disabled) = (self.value.clone(), self.change, self.disabled);
        });
        let line = if open { query } else { chosen.clone().unwrap_or_default() };
        let filled = !line.is_empty();
        let hint = chosen.clone().or(self.placeholder).unwrap_or_else(|| tr("Search or select…", cx));
        input.update(cx, |input, cx| {
            // While it is open its text is what is typed, which this frame may know before the list hears of it.
            if !open && input.value() != line {
                input.set_value(line, window, cx);
            }
            input.set_placeholder(hint.clone(), window, cx);
        });

        // A chosen label rises into the field.
        let turn = state.read(cx).turn;
        let settled = arrive(part(&format!("value-{turn}")), open || turn == 0, Transition::new(duration::STANDARD).easing(ease_enter()), window, cx);
        let rise = if self.value.is_empty() { 0. } else { (1. - settled) * 0.35 * 14. };
        let turned = chevron(&self.id, 16., open, window, cx);
        let focused = input.focus_handle(cx).is_focused(window) && !self.disabled;
        // Read here and not from the field's events, which an inactive window does not send.
        let was = state.update(cx, |state, _| std::mem::replace(&mut state.focused, focused));
        if was != focused {
            let state = state.clone();
            window.defer(cx, move |window, cx| {
                if focused { self::open(&state, window, cx) } else { Popup::close(&state.read(cx).popup.clone(), window, cx) }
            });
        }
        let at = popup.read(cx).at.clone();
        let look = look(cx);
        let (strong, back, muted) = (look.border_strong, look.surface_muted, look.text_muted);
        // One that is off is a line of text: the engine would fade its field once more.
        let inside = if self.disabled {
            text(div(), 400, 14., 20.).truncate().when(!filled, |line| line.text_color(muted)).child(if filled { chosen.unwrap_or_default() } else { hint }).into_any_element()
        } else {
            let mut field = kit::Input::new(&input).appearance(false).bordered(false).focus_bordered(false).aria_label(self.label.clone());
            field.style().refine(&text(StyleRefinement::default(), 400, 14., 20.).h_auto().p_0());
            field.into_any_element()
        };
        let pressed = state.clone();
        let control = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .min_h(px(32.))
            .items_center()
            .gap(px(6.))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(match (open, focused) {
                (true, _) => strong,
                (false, true) => look.ring,
                _ => transparent_black(),
            })
            .bg(if open { back } else { look.control_surface })
            .px(px(10.))
            .text_color(look.foreground)
            .transition_colors(duration::FAST)
            .when(self.disabled, |control| control.opacity(0.45))
            .when(!self.disabled, |control| control.hover(move |style| style.border_color(strong).bg(back)))
            .child(div().flex_none().text_color(muted).child(icon("search", 16.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .relative()
                    .top(px(rise))
                    .opacity(settled)
                    .capture_any_mouse_down(move |_, window, cx| {
                        let state = pressed.clone();
                        window.defer(cx, move |window, cx| self::open(&state, window, cx));
                    })
                    .child(inside),
            )
            .child(div().flex_none().text_color(muted).child(turned))
            .when(focused, |control| control.child(focus_ring(radius::CONTROL, 1., 0., cx)))
            .into_any_element();
        let floating = MOTION.sample(&self.id, open, window, cx).map(|(opacity, shift)| {
            let (state, value) = (state.clone(), self.value);
            let label = crate::i18n::tr_with("{label} options", &[("label", &self.label)], cx);
            Floating {
                at: at.clone(),
                place: Place { side: Side::Bottom, align: Align::Start, offset: 6., align_offset: 0., padding: 12., corner: false },
                popup: popup.clone(),
                depth: 0,
                shift,
                build: Some(Box::new(move |anchor, window, cx| list(&state, options, value, label, anchor, opacity, window, cx))),
            }
        });
        let mut whole = div().flex().flex_col().min_w_0();
        whole.style().refine(&self.style);
        whole.child(Anchored { child: control, popup, opens: Opens::Never, at, floating, over: None })
    }
}

#[allow(clippy::too_many_arguments)]
fn list(state: &Entity<State>, options: Vec<Choice>, value: SharedString, label: SharedString, anchor: Bounds<Pixels>, opacity: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let most = 300f32.min(f32::from(window.viewport_size().height) * 0.4);
    let height = if options.is_empty() { 40. } else { (options.len() as f32 * ROW).min(most) };
    let height = spring("height", height, SMOOTH.with_travel(!look(cx).reduced_motion), window, cx);
    let empty = options.is_empty().then(|| arrive("empty".into(), false, Transition::new(duration::STANDARD).easing(ease_enter()), window, cx));
    let nothing = tr("No matches found", cx);
    let look = look(cx);
    let (lit, muted) = (look.surface_muted, look.text_muted);
    let (row, scroll) = (state.read(cx).row, state.read(cx).scroll.clone());
    let rows = options.into_iter().enumerate().map(|(index, choice)| {
        let (moved, clicked) = (state.downgrade(), state.clone());
        let chosen = choice.value == value;
        text(div().id(("option", index)), 400, 14., 20.)
            .role(Role::ListBoxOption)
            .aria_label(choice.label.clone())
            .aria_selected(chosen)
            .flex()
            .flex_none()
            .min_h(px(ROW))
            .items_center()
            .justify_between()
            .gap(px(10.))
            .rounded(radius::CONTROL)
            .px(px(10.))
            .whitespace_nowrap()
            .transition_colors(duration::INSTANT)
            .when(row == Some(index), |option| option.bg(lit))
            .when(choice.disabled, |option| option.aria_disabled(true).opacity(0.5))
            .when(!choice.disabled, |option| {
                option
                    .cursor_pointer()
                    .on_mouse_move(move |_, _, cx| {
                        if let Some(state) = moved.upgrade() {
                            mark(&state, index, cx);
                        }
                    })
                    .on_click(move |_, window, cx| choose(&clicked, index, window, cx))
            })
            .map(|option| match choice.row {
                Some(row) => option.child(row),
                None => option.child(div().min_w_0().truncate().child(choice.label)).when(chosen, |option| option.child(div().flex_none().child(icon("check", 16.)))),
            })
    });
    let empty = empty.map(|shown| text(div(), 400, 14., 20.).id("empty").role(Role::Status).p(px(10.)).relative().top(px((1. - shown) * 4.)).opacity(shown).text_color(muted).child(nothing));
    // It belongs to the page, so its words have the page's font.
    text(div(), 400, 16., 24.)
        .id("popup")
        .font(look.sans.clone())
        .w(anchor.size.width)
        .overflow_hidden()
        .rounded(radius::PANEL)
        .border_1()
        .border_color(look.border)
        .bg(look.surface_raised)
        .p(px(4.))
        .text_color(look.foreground)
        .shadow(raised())
        .opacity(opacity)
        .child(
            div().h(px(height)).overflow_hidden().child(
                div()
                    .id("rows")
                    .role(Role::ListBox)
                    .aria_label(label)
                    .flex()
                    .flex_col()
                    .max_h(px(most))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .children(rows)
                    .children(empty),
            ),
        )
        .into_any_element()
}
