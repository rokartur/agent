//! `@rokartur/ui/input`: one line of text with its label over it and what is to say about it under it.
//!
//! The text lives in an [`InputState`], which the view keeps and subscribes to:
//!
//! ```ignore
//! let name = cx.new(|cx| InputState::new(window, cx).placeholder("My project"));
//! cx.subscribe_in(&name, window, |this, name, event: &component::input::InputEvent, window, cx| …);
//! Input::new(&name, "Name").error(error).w(px(280.))
//! ```

use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Edges, Entity, FocusHandle, Focusable as _, SharedString, StyleRefinement, Window, div, px, transparent_black};
pub use kit::{InputContentType, InputState};

use super::focus_ring;
use crate::look::{duration, fade, look, radius, text};

/// What a text field shows besides its text, the same for one line and for many.
#[derive(Default)]
pub(super) struct Field {
    pub label: SharedString,
    pub label_shown: bool,
    pub description: Option<SharedString>,
    pub error: Option<SharedString>,
    pub invalid: bool,
    pub disabled: bool,
    pub read_only: bool,
    pub style: StyleRefinement,
}

/// The methods every text field has.
macro_rules! field_methods {
    ($field:ty) => {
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

            /// What is wrong with its text, shown under it.
            pub fn error(mut self, text: Option<impl Into<gpui_kit::SharedString>>) -> Self {
                self.field.error = text.map(Into::into).filter(|text| !text.is_empty());
                self
            }

            /// Marks its text as wrong without saying why.
            pub fn invalid(mut self, invalid: bool) -> Self {
                self.field.invalid = invalid;
                self
            }

            pub fn disabled(mut self, disabled: bool) -> Self {
                self.field.disabled = disabled;
                self
            }

            pub fn read_only(mut self, read_only: bool) -> Self {
                self.field.read_only = read_only;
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
    numeric: bool,
    field: Field,
}

field_methods!(Input);

impl Input {
    pub fn new(state: &Entity<InputState>, label: impl Into<SharedString>) -> Input {
        Input { state: state.clone(), content: None, numeric: false, field: Field { label: label.into(), ..Field::default() } }
    }

    /// What is written in it: an address, a password.
    pub fn content(mut self, content: InputContentType) -> Input {
        self.content = Some(content);
        self
    }

    /// Tells a screen reader it takes a number; which keys count it up and down is the view's to say.
    pub fn numeric(mut self) -> Input {
        self.numeric = true;
        self
    }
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
            .when(self.numeric, |inside| inside.role(gpui_kit::Role::NumberInput));
        let edges = Edges { left: px(12.), right: px(12.), ..Edges::default() };
        let style = inner_style(&self.field, edges, cx);
        inside.style().refine(&style);
        frame(self.field, &focus, 32., inside, window, cx)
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
pub(super) fn frame(field: Field, focus: &FocusHandle, height: f32, inside: impl IntoElement, window: &mut Window, cx: &mut App) -> Div {
    let look = look(cx);
    let invalid = field.invalid || field.error.is_some();
    let focused = focus.is_focused(window) && !field.disabled;
    let corners = field.style.corner_radii.top_left.map_or(radius::CONTROL, |corner| corner.to_pixels(window.rem_size()));
    let border = match (invalid, focused) {
        (true, _) => look.danger,
        (false, true) => look.ring,
        (false, false) => transparent_black(),
    };
    let strong = look.border_strong;
    let (muted, danger) = (look.text_muted, look.danger);
    let mut outside = div()
        .id("field")
        .relative()
        .flex()
        .w_full()
        .min_h(px(height))
        .rounded(radius::CONTROL)
        .border_1()
        .border_color(border)
        .bg(if field.disabled { fade(look.control_surface, 0.45) } else { look.control_surface })
        .text_color(look.foreground)
        .transition_colors(duration::STANDARD)
        .when(!invalid && !field.disabled, |outside| outside.hover(move |style| style.border_color(strong)));
    outside.style().refine(&StyleRefinement { padding: Default::default(), text: Default::default(), ..field.style });
    let outside = outside.child(inside).when(focused, |outside| outside.child(focus_ring(corners, 1., 1., cx)));
    let label = field.label_shown.then(|| {
        let focus = focus.clone();
        text(div(), 500, 14., 20.).id("label").mb(px(6.)).on_click(move |_, window, cx| focus.focus(window, cx)).child(field.label)
    });
    let message = |line: SharedString, color| text(div(), 400, 12., 16.).pt(px(8.)).text_color(color).child(line);
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .children(label)
        .child(outside)
        .children(field.description.map(|line| message(line, muted)))
        .children(field.error.map(|line| message(line, danger).id("error").role(gpui_kit::Role::Alert)))
}
