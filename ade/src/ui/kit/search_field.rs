//! `@rokartur/ui/search-field`: a field to look for something, with a button that empties it.
//!
//! The text lives in an [`InputState`] the view keeps, as with [`super::input::Input`]; emptying it is a change too.

use gpui_kit::base;
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Focusable as _, SharedString, Window, div, px, transparent_black};

use super::input::InputState;
use super::overlay::{arrive, ease_standard};
use super::{focus_ring, focus_visible};
use crate::i18n::tr;
use crate::look::{duration, look, radius, text};
use crate::ui::icons::icon;

#[derive(IntoElement)]
pub struct SearchField {
    state: Entity<InputState>,
    label: SharedString,
    label_shown: bool,
    disabled: bool,
}

impl SearchField {
    pub fn new(state: &Entity<InputState>, label: impl Into<SharedString>) -> SearchField {
        SearchField { state: state.clone(), label: label.into(), label_shown: false, disabled: false }
    }

    /// Shows its label over it; without this only a screen reader hears it.
    pub fn labelled(mut self) -> SearchField {
        self.label_shown = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> SearchField {
        self.disabled = disabled;
        self
    }
}

/// Empties the field and keeps the focus in it.
fn clear(state: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    state.update(cx, |state, cx| state.clean(window, cx));
    state.focus_handle(cx).focus(window, cx);
}

impl RenderOnce for SearchField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (id, focus) = (self.state.entity_id(), self.state.focus_handle(cx));
        let (focused, filled) = (focus.is_focused(window) && !self.disabled, !self.state.read(cx).value().is_empty());
        let clearing = filled.then(|| {
            let shown = arrive(("clear-shown", id).into(), false, base::motion::Transition::new(duration::FAST).easing(ease_standard()), window, cx);
            let focus = window.use_keyed_state(("clear-focus", id), cx, |_, cx| cx.focus_handle()).read(cx).clone();
            (shown, focus)
        });
        let look = look(cx);
        let (strong, muted, back, foreground) = (look.border_strong, look.text_muted, look.surface_muted, look.foreground);
        let mut inside = kit::Input::new(&self.state).appearance(false).bordered(false).focus_bordered(false).disabled(self.disabled).role(gpui_kit::Role::SearchInput).aria_label(self.label.clone());
        inside.style().refine(&text(gpui_kit::StyleRefinement::default(), 400, 14., 20.).h_auto().p_0());
        let (state, escape) = (self.state.clone(), self.state.clone());
        let button = clearing.map(|(shown, focus)| {
            let ring = focus_visible(&focus, window).then(|| focus_ring(radius::CONTROL, 0., 1., cx));
            base::Button::new("clear")
                .track_focus(&focus)
                .accessibility_label(tr("Clear search", cx))
                .relative()
                .flex()
                .size(px(24.))
                .items_center()
                .justify_center()
                .rounded(radius::CONTROL)
                .text_color(muted)
                .cursor_pointer()
                .opacity(shown)
                .transition_colors(duration::FAST)
                .hover(move |style| style.bg(back).text_color(foreground))
                .active(|style| style.scale(0.96))
                .on_click(move |_, window, cx| clear(&state, window, cx))
                .child(icon("x", 16.))
                .children(ring)
        });
        let label = self.label_shown.then(|| text(div(), 500, 14., 20.).id("label").on_click(move |_, window, cx| focus.focus(window, cx)).child(self.label));
        div().id(("search-field", id)).flex().flex_col().min_w_0().gap(px(6.)).children(label).child(
            div()
                .id("search")
                .relative()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(32.))
                .rounded(radius::CONTROL)
                .border_1()
                .border_color(if focused { look.ring } else { transparent_black() })
                .bg(look.control_surface)
                .px(px(10.))
                .text_color(foreground)
                .transition_colors(duration::FAST)
                .when(!focused, |field| field.hover(move |style| style.border_color(strong)))
                // The browser's own: Escape empties a search field, and what the field is in hears it too.
                .on_action(move |_: &kit::Escape, window, cx| {
                    // An empty one has not changed: a list under it keeps its chosen row.
                    if !escape.read(cx).value().is_empty() {
                        escape.update(cx, |state, cx| state.clean(window, cx));
                    }
                    cx.propagate();
                })
                .child(div().flex_none().text_color(if focused || filled { foreground } else { muted }).transition_colors(duration::FAST).child(icon("search", 16.)))
                .child(div().flex_1().min_w_0().child(inside))
                // The button's place is kept, so that the text does not move when it appears.
                .child(div().flex_none().size(px(24.)).children(button))
                .when(focused, |field| field.child(focus_ring(radius::CONTROL, 1., 0., cx))),
        )
    }
}
