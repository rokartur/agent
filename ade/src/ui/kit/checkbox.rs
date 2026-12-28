//! `@rokartur/ui/checkbox`.

use std::rc::Rc;

use gpui_kit::base::{self, CheckboxState, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Hsla, PressPace, SharedString, Window, div, px, transparent_black};

use super::line_icon::drawing;
use super::{OFF, focus_ring, focus_visible, motion, off, part};
use crate::look::{duration, fade, look, radius, text};

type Change = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    state: CheckboxState,
    disabled: bool,
    label: Option<AnyElement>,
    description: Option<SharedString>,
    muted: Option<Hsla>,
    name: Option<SharedString>,
    change: Option<Change>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Checkbox {
        Checkbox {
            id: id.into(),
            state: if checked { CheckboxState::Checked } else { CheckboxState::Unchecked },
            disabled: false,
            label: None,
            description: None,
            muted: None,
            name: None,
            change: None,
        }
    }

    /// Neither on nor off: some of what it stands for is.
    pub fn indeterminate(mut self, indeterminate: bool) -> Checkbox {
        if indeterminate {
            self.state = CheckboxState::Indeterminate;
        }
        self
    }

    /// The text beside it, which toggles it too and is its name.
    pub fn label(mut self, label: impl Into<SharedString>) -> Checkbox {
        let label = label.into();
        self.name.get_or_insert_with(|| label.clone());
        self.label = Some(label.into_any_element());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Checkbox {
        self.description = Some(description.into());
        self
    }

    /// The color of the description, the muted one without it.
    pub fn muted(mut self, color: Hsla) -> Checkbox {
        self.muted = Some(color);
        self
    }

    /// Its name for a screen reader and the driver, `aria-label`.
    pub fn name(mut self, name: impl Into<SharedString>) -> Checkbox {
        self.name = Some(name.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Checkbox {
        self.disabled = disabled;
        self
    }

    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Checkbox {
        self.change = Some(Rc::new(change));
        self
    }
}

/// The three points the check and the dash share, so that one turns into the other, drawn up to `drawn` of their length.
fn mark(dash: f32, drawn: f32) -> String {
    let check = [(4.25, 9.25), (7.25, 12.25), (13.75, 5.75)];
    let line = [(4.75, 9.), (9., 9.), (13.25, 9.)];
    let between = |a: (f32, f32), b: (f32, f32), at: f32| (a.0 + (b.0 - a.0) * at, a.1 + (b.1 - a.1) * at);
    let [a, b, c] = std::array::from_fn(|index| between(check[index], line[index], dash));
    let long = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
    let (first, second) = (long(a, b), long(b, c));
    let left = (first + second) * drawn;
    let (b, c) = if left < first { (between(a, b, left / first), None) } else { (b, Some(between(b, c, (left - first) / second))) };
    let c = c.map(|c| format!("L{:.3} {:.3}", c.0, c.1)).unwrap_or_default();
    format!("M{:.3} {:.3}L{:.3} {:.3}{c}", a.0, a.1, b.0, b.1)
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let on = self.state != CheckboxState::Unchecked;
        let target = if on { 1. } else { 0. };
        let fading = Transition::new(if on { duration::INSTANT } else { duration::FAST }).easing(motion::easing(motion::STANDARD));
        let opacity = transition(part(&self.id, "opacity"), target, fading, window, cx);
        let grown = motion::spring(part(&self.id, "grown"), target, motion::SNAPPY, window, cx);
        let dash = motion::spring(part(&self.id, "dash"), if self.state == CheckboxState::Indeterminate { 1. } else { 0. }, motion::MORPH, window, cx);
        // Each drawing is a picture the window keeps, so it takes no more steps than there are frames on the way.
        let step = |value: f32| (value * 60.).round() / 60.;

        let ring = (focus_visible(&focus, window) && !self.disabled).then(|| focus_ring(radius::CONTROL, 0., 1., cx));
        let look = look(cx);
        let hover = look.border_strong;
        let (mut empty, mut filled, mut glyph) = (fade(look.control_track, 0.9), look.control_on, look.control_glyph);
        if self.disabled {
            (empty, filled, glyph) = (fade(empty, OFF), off(filled, look), off(glyph, look));
        }
        let group: SharedString = format!("checkbox {}", self.id).into();
        let square = div()
            .id(part(&self.id, "square"))
            .relative()
            .size(px(16.))
            .rounded(px(5.))
            .border_1()
            .border_color(if on { filled } else { transparent_black() })
            .bg(empty)
            .transition_colors(duration::FAST)
            .press_pace(PressPace::Eased { down: duration::INSTANT, colors: Some(duration::INSTANT) })
            .when(!self.disabled, |square| square.group_active(group.clone(), |style| style.scale(0.95)))
            .when(!on && !self.disabled, |square| square.group_hover(group.clone(), move |style| style.border_color(hover)))
            .child(div().absolute().inset(px(-1.)).rounded(px(5.)).bg(filled).opacity(opacity).scale(0.6 + 0.4 * grown))
            .child(div().absolute().inset(px(-1.)).text_color(glyph).opacity(opacity).child(drawing(&mark(step(dash), step(grown)), 18., 16., 1.75)));
        let next = self.state != CheckboxState::Checked;
        let change = self.change.filter(|_| !self.disabled);
        let control = base::Checkbox::new(self.id.clone())
            .state(self.state)
            .disabled(self.disabled)
            .track_focus(&focus)
            .when_some(self.name, |control, name| control.accessibility_label(name))
            .when_some(self.description.clone(), |control, description| control.aria_description(description))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded(radius::CONTROL)
            .when(!self.disabled, |control| control.cursor_pointer())
            .group(group)
            .when_some(change.clone(), |control, change| control.on_change(move |_, _, window, cx| change(next, window, cx)))
            .child(square)
            .children(ring);
        let words = (self.label.is_some() || self.description.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(2.))
                .ml(px(1.))
                // The first line of the label stands in the middle of the control: (32 - 14 × 1.4) / 2.
                .pt(px(6.2))
                .children(self.label.map(|label| {
                    text(div(), 500, 14., 20.)
                        .id(part(&self.id, "label"))
                        .text_color(look.foreground)
                        .when_some(change, |label, change| label.on_click(move |_, window, cx| change(next, window, cx)))
                        .child(label)
                }))
                .children(self.description.map(|description| text(div(), 400, 12., 16.).text_color(self.muted.unwrap_or(look.text_muted)).child(description)))
        });
        div().flex().min_w_0().items_start().child(control).children(words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        assert_eq!(mark(0., 1.), "M4.250 9.250L7.250 12.250L13.750 5.750");
        assert_eq!(mark(1., 1.), "M4.750 9.000L9.000 9.000L13.250 9.000");
        assert_eq!(mark(1., 0.25), "M4.750 9.000L6.875 9.000");
    }
}
