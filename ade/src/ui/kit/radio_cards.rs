//! `@rokartur/ui/radio-cards`, in its `list` layout, the one the app uses.

use std::rc::Rc;

use gpui_kit::base::{self, ElementExt as _, Transition, spring, transition};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, ElementId, FocusHandle, KeyDownEvent, Pixels, Role, SharedString, StyleRefinement, Toggled, Window, div, px};

use super::strip::key_target;
use super::{focus_ring, focus_visible, motion, part};
use crate::look::{duration, look, mix, radius, text};

#[derive(Clone, Debug, Default)]
pub struct Card {
    label: SharedString,
    description: Option<SharedString>,
    disabled: bool,
}

impl Card {
    pub fn new(label: impl Into<SharedString>) -> Card {
        Card { label: label.into(), ..Card::default() }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Card {
        self.description = Some(description.into());
        self
    }

    /// Cannot be chosen, for `reason`, which stands in place of the description.
    pub fn disabled(mut self, reason: Option<SharedString>) -> Card {
        self.disabled = true;
        self.description = reason.or(self.description);
        self
    }
}

type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// One of a list of cards. It names them by their place in it.
#[derive(IntoElement)]
pub struct RadioCards {
    id: ElementId,
    name: SharedString,
    cards: Vec<Card>,
    chosen: Option<usize>,
    choose: Option<Choose>,
    style: StyleRefinement,
}

impl RadioCards {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, cards: Vec<Card>, chosen: Option<usize>) -> RadioCards {
        RadioCards { id: id.into(), name: name.into(), cards, chosen, choose: None, style: StyleRefinement::default() }
    }

    pub fn on_choose(mut self, choose: impl Fn(usize, &mut Window, &mut App) + 'static) -> RadioCards {
        self.choose = Some(Rc::new(choose));
        self
    }
}

impl Styled for RadioCards {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[derive(Default)]
struct State {
    handles: Vec<FocusHandle>,
    /// Where the list and each card were drawn last.
    list: Bounds<Pixels>,
    cards: Vec<Bounds<Pixels>>,
}

impl RenderOnce for RadioCards {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.cards.len();
        let state = window.use_keyed_state(part(&self.id, "cards"), cx, |_, _| State::default());
        state.update(cx, |state, cx| {
            state.handles.resize_with(count, || cx.focus_handle());
            state.cards.resize(count, Bounds::default());
        });
        let (handles, list, places) = {
            let state = state.read(cx);
            (state.handles.clone(), state.list, state.cards.clone())
        };
        let chosen = self.chosen.filter(|chosen| *chosen < count);
        // The ring goes to the chosen card with a spring once it has a place; the first one it only fades in at.
        let ring = chosen.map(|chosen| places[chosen]).filter(|place| place.size.width > px(0.)).map(|place| {
            let mut to = |name, target: Pixels| px(spring(part(&self.id, name), f32::from(target), motion::GLIDE, window, cx));
            let (x, y) = (to("x", place.origin.x - list.origin.x), to("y", place.origin.y - list.origin.y));
            let (width, height) = (to("width", place.size.width), to("height", place.size.height));
            div().absolute().left(x).top(y).w(width).h(height).rounded(radius::SURFACE).border(px(1.5)).border_color(look(cx).control_on)
        });
        let off: Vec<_> = self.cards.iter().map(|card| card.disabled).collect();
        let stop = chosen.filter(|chosen| !off[*chosen]).or_else(|| off.iter().position(|off| !off));
        let choose = self.choose;
        let on_key = {
            let (choose, handles) = (choose.clone(), handles.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let at = handles.iter().position(|handle| handle.is_focused(window));
                let Some(at) = at.filter(|_| !event.keystroke.modifiers.modified()) else { return };
                let Some(next) = key_target(&event.keystroke.key, true, at, &off) else { return };
                cx.stop_propagation();
                window.prevent_default();
                handles[next].focus(window, cx);
                if let Some(choose) = choose.as_ref().filter(|_| Some(next) != chosen) {
                    choose(next, window, cx);
                }
            }
        };
        let cards: Vec<_> = self
            .cards
            .into_iter()
            .zip(handles)
            .enumerate()
            .map(|(index, (card, handle))| {
                let id = ElementId::from((self.id.clone(), index.to_string()));
                let checked = chosen == Some(index);
                let off = card.disabled;
                let dot = spring(part(&id, "dot"), if checked { 1. } else { 0. }, motion::SNAPPY, window, cx);
                let seen = focus_visible(&handle, window);
                let outline = seen.then(|| focus_ring(radius::SURFACE, 1., 1., cx));
                let look = look(cx);
                let (strong, pressed) = (look.border_strong, look.surface_pressed);
                let back = if checked {
                    mix(look.control_on, 0.04, look.surface)
                } else if off || seen {
                    look.surface_muted
                } else {
                    look.surface
                };
                let (choose, placed) = (choose.clone().filter(|_| !off && !checked), state.clone());
                let edge = if checked { look.control_on } else if off { look.border } else { look.border_strong };
                text(base::Button::new(id.clone()), 400, 14., 20.)
                    .role(Role::RadioButton)
                    .track_focus(&handle)
                    .tab_stop(stop == Some(index))
                    .accessibility_label(card.label.clone())
                    .when_some(card.description.clone(), |button, description| button.aria_description(description))
                    .aria_toggled(if checked { Toggled::True } else { Toggled::False })
                    .aria_disabled(off)
                    .relative()
                    .w_full()
                    .justify_start()
                    .gap(px(12.))
                    .py(px(13.))
                    .pr(px(16.))
                    .pl(px(14.))
                    .rounded(radius::SURFACE)
                    .border_1()
                    .border_color(if !checked && seen { look.border_strong } else { look.border })
                    .bg(back)
                    .transition_colors(duration::FAST)
                    .when(!off, |button| button.cursor_pointer())
                    .when(!off && !checked, |button| button.hover(move |style| style.border_color(strong)).active(move |style| style.bg(pressed)))
                    .when_some(choose, |button, choose| button.on_click(move |_, window, cx| choose(index, window, cx)))
                    .child(
                        div()
                            .id(part(&id, "indicator"))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .rounded_full()
                            .border(px(1.5))
                            .border_color(edge)
                            .when(checked, |indicator| indicator.bg(look.control_on))
                            .transition_colors(duration::FAST)
                            .child(div().size(px(6. * dot)).rounded_full().bg(look.control_glyph)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(if off { look.text_muted } else { look.foreground })
                                    .child(card.label),
                            )
                            .children(card.description.map(|description| text(div(), 400, 12., 16.).text_color(look.text_secondary).child(description))),
                    )
                    // The bounds are the padding box's, a border inside of the card's.
                    .on_prepaint(move |bounds, window, cx| {
                        let bounds = bounds.dilate(px(1.));
                        placed.update(cx, |state, _| {
                            if std::mem::replace(&mut state.cards[index], bounds) != bounds {
                                window.request_animation_frame();
                            }
                        })
                    })
                    .children(outline)
            })
            .collect();
        let shown = transition(
            part(&self.id, "ring"),
            if ring.is_some() { 1. } else { 0. },
            Transition::new(duration::FAST).easing(motion::easing(motion::STANDARD)),
            window,
            cx,
        );
        let mut root = div().id(self.id).role(Role::RadioGroup).aria_label(self.name).relative().flex().flex_col().gap(px(8.)).on_key_down(on_key);
        root.style().refine(&self.style);
        root.on_prepaint(move |bounds, _, cx| state.update(cx, |state, _| state.list = bounds)).children(cards).children(ring.map(|ring| ring.opacity(shown)))
    }
}
