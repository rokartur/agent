//! `@rokartur/ui/input`: one line of text with its label over it and what is to say about it under it.
//!
//! The text lives in an [`InputState`], which the view keeps and subscribes to:
//!
//! ```ignore
//! let name = cx.new(|cx| InputState::new(window, cx).placeholder("My project"));
//! cx.subscribe_in(&name, window, |this, name, event: &component::input::InputEvent, window, cx| …);
//! Input::new(&name, "Name").error(error).w(px(280.))
//! ```

use std::ops::RangeInclusive;

use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Edges, Entity, EntityId, FocusHandle, Focusable as _, Hsla, SharedString, Stateful, StyleRefinement, Window, div, px, transparent_black};
pub use kit::{InputContentType, InputState};

use super::focus_ring;
use super::placeholder::tinted;
use crate::look::elements::Asks;
use crate::look::{duration, fade, look, radius, text};

/// What a text field shows besides its text, the same for one line and for many.
#[derive(Default)]
pub(super) struct Field {
    pub label: SharedString,
    pub label_shown: bool,
    pub description: Option<SharedString>,
    pub muted: Option<Hsla>,
    pub described_by: Option<SharedString>,
    pub error: Option<SharedString>,
    pub invalid: bool,
    pub disabled: bool,
    pub read_only: bool,
    /// Without a box of its own: the panel around it is one.
    pub bare: bool,
    /// What lies over its box, such as the corner that drags it higher.
    pub over: Option<AnyElement>,
    pub style: StyleRefinement,
}

/// The methods every text field has.
macro_rules! field_methods {
    ($(#[$attribute:meta])* $field:ty) => {
        $(#[$attribute])*
        impl $field {
            /// Shows its label over it; without this only a screen reader hears it.
            pub fn labelled(mut self) -> Self {
                self.field.label_shown = true;
                self
            }

            /// A line under it that explains it.
            pub fn description(mut self, text: impl Into<gpui_kit::SharedString>) -> Self {
                self.field.description = Some(text.into());
                self
            }

            /// The color of that line and of the placeholder, the muted one without it.
            pub fn muted(mut self, color: gpui_kit::Hsla) -> Self {
                self.field.muted = Some(color);
                self
            }

            /// What a line elsewhere says of it, for a screen reader: `aria-describedby`.
            pub fn described_by(mut self, text: impl Into<gpui_kit::SharedString>) -> Self {
                self.field.described_by = Some(text.into());
                self
            }

            /// What is wrong with its text, shown under it.
            pub fn error(mut self, text: Option<impl Into<gpui_kit::SharedString>>) -> Self {
                self.field.error = text.map(Into::into).filter(|text| !text.is_empty());
                self
            }

            /// Marks its text as wrong without saying why.
            #[allow(dead_code)]
            pub fn invalid(mut self, invalid: bool) -> Self {
                self.field.invalid = invalid;
                self
            }

            pub fn disabled(mut self, disabled: bool) -> Self {
                self.field.disabled = disabled;
                self
            }
        }

        /// The style methods write over the field's box; its padding and text reach the text itself.
        impl gpui_kit::Styled for $field {
            fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
                &mut self.field.style
            }
        }
    };
}
pub(super) use field_methods;

#[derive(IntoElement)]
pub struct Input {
    state: Entity<InputState>,
    content: Option<InputContentType>,
    numbers: Option<(RangeInclusive<f64>, f64)>,
    search: bool,
    field: Field,
}

field_methods!(Input);

impl Input {
    pub fn new(state: &Entity<InputState>, label: impl Into<SharedString>) -> Input {
        Input { state: state.clone(), content: None, numbers: None, search: false, field: Field { label: label.into(), ..Field::default() } }
    }

    /// What is written in it: an address, a password.
    pub fn content(mut self, content: InputContentType) -> Input {
        self.content = Some(content);
        self
    }

    /// What is typed looks for something: the browser's `type="search"`, without the looks of `SearchField`.
    pub fn search(mut self) -> Input {
        self.search = true;
        self
    }

    /// A number: the up and down keys change it by `step`, inside `range`. What is typed may still be anything.
    pub fn number(mut self, range: RangeInclusive<f64>, step: f64) -> Input {
        self.numbers = Some((range, step));
        self
    }
}

/// The number a step from `text`, on the steps that `range` starts.
fn stepped(text: &str, range: &RangeInclusive<f64>, step: f64, up: bool) -> f64 {
    let from = text.trim().parse::<f64>().unwrap_or(0.);
    let steps = (from - range.start()) / step;
    let next = if up { (steps + 1e-9).floor() + 1. } else { (steps - 1e-9).ceil() - 1. };
    (range.start() + next * step).clamp(*range.start(), *range.end())
}

impl RenderOnce for Input {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.state.focus_handle(cx);
        let mut inside = kit::Input::new(&self.state)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .disabled(self.field.disabled)
            .readonly(self.field.read_only)
            .aria_label(self.field.label.clone())
            .when_some(self.content, |inside, content| inside.content_type(content))
            .when(self.search, |inside| inside.role(gpui_kit::Role::SearchInput))
            .when(self.numbers.is_some(), |inside| inside.role(gpui_kit::Role::NumberInput));
        let edges = Edges { left: px(12.), right: px(12.), ..Edges::default() };
        let style = inner_style(&self.field, edges, cx);
        inside.style().refine(&style);
        let keys = |up: bool| {
            let (state, numbers) = (self.state.clone(), self.numbers.clone().filter(|_| !self.field.disabled && !self.field.read_only));
            move |window: &mut Window, cx: &mut App| {
                let Some((range, step)) = &numbers else { return };
                let next = stepped(&state.read(cx).value(), range, *step, up).to_string();
                state.update(cx, |state, cx| {
                    state.select_all(window, cx);
                    state.replace(next, window, cx);
                });
                cx.stop_propagation();
            }
        };
        let (up, down) = (keys(true), keys(false));
        // While a secret is typed no theme's CSS applies.
        let secret = matches!(self.content, Some(InputContentType::Password)).then_some(Asks);
        let inside = div()
            .children(secret)
            .flex()
            .flex_1()
            .min_w_0()
            .capture_action(move |_: &kit::MoveUp, window, cx| up(window, cx))
            .capture_action(move |_: &kit::MoveDown, window, cx| down(window, cx))
            .child(tinted(inside, &self.state, self.field.muted));
        // A masked field tells nobody its text and one with a text none its placeholder, only an end to end test.
        frame(self.state.entity_id(), self.field, &focus, 32., inside, window, cx)
            .data("value", self.state.read(cx).value())
            .data("placeholder", self.state.read(cx).presentation().placeholder().clone())
    }
}

/// The text's own part of the field's style: its padding, by default `edges`, and its font.
pub(super) fn inner_style(field: &Field, edges: Edges<gpui_kit::Pixels>, cx: &App) -> StyleRefinement {
    let style = &field.style;
    let mut inner = text(StyleRefinement::default(), 400, 14., 20.).h_auto().pt(edges.top).pr(edges.right).pb(edges.bottom).pl(edges.left);
    inner.refine(&StyleRefinement { padding: style.padding.clone(), text: style.text.clone(), ..StyleRefinement::default() });
    if field.disabled {
        // The web fades a field to 45 %, and the engine halves the text of one that is off.
        inner = inner.text_color(fade(look(cx).foreground, 0.9));
    }
    inner
}

/// The box around a field's text, `height` high at least, with its label and messages.
pub(super) fn frame(id: EntityId, field: Field, focus: &FocusHandle, height: f32, inside: impl IntoElement, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let look = look(cx);
    let invalid = field.invalid || field.error.is_some();
    let focused = focus.contains_focused(window, cx) && !field.disabled;
    let corners = field.style.corner_radii.top_left.map_or(radius::CONTROL.into(), |corner| corner.to_pixels(window.rem_size()));
    let edge = field.style.border_widths.top.map_or(1., |edge| f32::from(edge.to_pixels(window.rem_size())));
    let border = match (invalid, focused) {
        (true, _) => look.danger,
        (false, true) if !field.bare => look.ring,
        _ => transparent_black(),
    };
    let strong = look.border_strong;
    let (muted, danger) = (field.muted.unwrap_or(look.text_muted), look.danger);
    let mut outside = div()
        .id("field")
        .relative()
        .flex()
        .w_full()
        .min_h(px(height))
        .rounded(radius::CONTROL)
        .border_1()
        .border_color(border)
        .bg(match (field.bare, field.disabled) {
            (true, _) => transparent_black(),
            (_, true) => fade(look.control_surface, 0.45),
            _ => look.control_surface,
        })
        .text_color(look.foreground)
        .transition_colors(duration::FAST)
        .when(!invalid && !field.disabled && !field.bare, |outside| outside.hover(move |style| style.border_color(strong)));
    outside.style().refine(&StyleRefinement { padding: Default::default(), text: Default::default(), ..field.style });
    let outside = outside.child(inside).children(field.over).when(focused && !field.bare, |outside| outside.child(focus_ring(corners, edge, 1., cx)));
    let label = field.label_shown.then(|| {
        let focus = focus.clone();
        text(div(), 500, 14., 20.).id("label").mb(px(6.)).on_click(move |_, window, cx| focus.focus(window, cx)).child(field.label)
    });
    let message = |line: SharedString, color| text(div(), 400, 12., 16.).pt(px(8.)).text_color(color).child(line);
    // The kit's own field says none of these, so an end to end test hears them of the box around it.
    let said = field.error.clone().or_else(|| field.description.clone()).or_else(|| field.described_by.clone()).unwrap_or_default();
    div()
        .id(("text-field", id))
        .data("field", "")
        .data("aria-invalid", invalid)
        .data("aria-disabled", field.disabled)
        .data("description", said)
        .data("aria-readonly", field.read_only)
        .flex()
        .flex_col()
        .min_w_0()
        .children(label)
        .child(outside)
        .children(field.description.map(|line| message(line, muted)))
        .children(field.error.map(|line| message(line, danger).id("error").role(gpui_kit::Role::Alert)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_goes_from_step_to_step_and_stays_in_its_range() {
        assert_eq!(stepped("5", &(1. ..=90.), 1., true), 6.);
        assert_eq!(stepped("90", &(1. ..=90.), 1., true), 90.);
        assert_eq!(stepped("", &(1. ..=90.), 1., false), 1.);
        // Between two steps it goes to the next one.
        assert_eq!(stepped("7", &(0. ..=60.), 5., true), 10.);
        assert_eq!(stepped("7", &(0. ..=60.), 5., false), 5.);
        assert_eq!(stepped("0.3", &(0. ..=1.), 0.1, true).to_string(), "0.4");
    }
}
