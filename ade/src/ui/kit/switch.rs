//! `@rokartur/ui/switch`.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{self, spring};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FocusHandle, MouseButton, SharedString, StyleRefinement, Window, div, px};

use super::{focus_ring, focus_visible, motion, part};
use crate::look::{duration, look, resting, text};

const THUMB: f32 = 16.;
const TRAVEL: f32 = 12.;
/// How much wider the thumb is while it is held.
const STRETCH: f32 = 3.;
/// A switch turned without being held stretches on its way.
const TURN: Duration = Duration::from_millis(240);

type Change = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    disabled: bool,
    label: Option<SharedString>,
    name: Option<SharedString>,
    focus: Option<FocusHandle>,
    change: Option<Change>,
    style: StyleRefinement,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Switch {
        Switch { id: id.into(), on, disabled: false, label: None, name: None, focus: None, change: None, style: StyleRefinement::default() }
    }

    /// The text beside it, which is also its name.
    pub fn label(mut self, label: impl Into<SharedString>) -> Switch {
        self.label = Some(label.into());
        self
    }

    /// Its name for a screen reader and the driver, `aria-label`.
    pub fn name(mut self, name: impl Into<SharedString>) -> Switch {
        self.name = Some(name.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Switch {
        self.disabled = disabled;
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Switch {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Switch {
        self.change = Some(Rc::new(change));
        self
    }
}

impl Styled for Switch {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// How the thumb was last let go.
#[derive(Default)]
struct Hold {
    held: bool,
    released: Option<std::time::Instant>,
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus.unwrap_or_else(|| window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone());
        let hold = window.use_keyed_state(part(&self.id, "hold"), cx, |_, _| Hold::default());
        let on = self.on;
        let extra = if hold.read(cx).held && !self.disabled && !look(cx).reduced_motion { STRETCH } else { 0. };
        let x = spring(part(&self.id, "x"), if on { TRAVEL - extra } else { 0. }, motion::MORPH, window, cx);
        let mut width = spring(part(&self.id, "width"), THUMB + extra, motion::SNAPPY, window, cx);
        let turned = motion::swapped(part(&self.id, "turn"), &if on { "on" } else { "off" }.into(), TURN, window, cx);
        // Holding it has stretched it already: letting go adds no second stretch.
        let held = hold.read(cx).released.is_some_and(|at| cx.background_executor().now().saturating_duration_since(at) < Duration::from_millis(250));
        if let Some((_, elapsed)) = turned.filter(|_| !held) {
            let at = elapsed.as_secs_f32() / TURN.as_secs_f32();
            let grown = if at < 0.4 {
                motion::easing([0., 0., 0.58, 1.]).sample(at / 0.4)
            } else {
                1. - motion::easing([0.42, 0., 0.58, 1.]).sample((at - 0.4) / 0.6)
            };
            width *= 1. + 0.16 * grown;
        }
        let wider = width - THUMB - extra;

        let ring = (focus_visible(&focus, window) && !self.disabled).then(|| focus_ring(px(10.), 0., 2., cx));
        let look = look(cx);
        let (track, over) = (look.control_track, look.control_track_hover);
        let group: SharedString = format!("switch {}", self.id).into();
        let press = |held: bool| {
            let hold = hold.clone();
            move |cx: &mut App| {
                let now = cx.background_executor().now();
                hold.update(cx, |hold, cx| {
                    if hold.held != held {
                        (hold.held, hold.released) = (held, (!held).then_some(now));
                        cx.notify();
                    }
                })
            }
        };
        let (down, up, out, space, lift) = (press(true), press(false), press(false), press(true), press(false));
        let mut switch = text(base::Switch::new(self.id.clone()), 400, 14., 20.)
            .checked(on)
            .disabled(self.disabled)
            .track_focus(&focus)
            .when_some(self.name.or(self.label.clone()), |switch, name| switch.accessibility_label(name))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .min_h(px(32.))
            .text_color(look.foreground)
            .when(self.disabled, |switch| switch.opacity(0.45))
            .when(!self.disabled, |switch| switch.cursor_pointer());
        switch.style().refine(&self.style);
        switch
            .group(group.clone())
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| out(cx))
            .on_key_down(move |event, _, cx| {
                if event.keystroke.key == "space" {
                    space(cx)
                }
            })
            .on_key_up(move |_, _, cx| lift(cx))
            .when_some(self.change, |switch, change| switch.on_change(move |on, _, window, cx| change(on, window, cx)))
            .child(
                div()
                    .id(part(&self.id, "track"))
                    .relative()
                    .flex_none()
                    .w(px(32.))
                    .h(px(20.))
                    .rounded_full()
                    .bg(track)
                    .transition_colors(duration::FAST)
                    .when(!on && !self.disabled, |track| track.group_hover(group, move |style| style.bg(over)))
                    .child(
                        div()
                            .id(part(&self.id, "on"))
                            .absolute()
                            .inset_0()
                            .rounded_full()
                            .bg(look.control_on)
                            .opacity(if on { 1. } else { 0. })
                            .transition_colors(duration::STANDARD),
                    )
                    .child(
                        div()
                            .id(part(&self.id, "thumb"))
                            .absolute()
                            .top(px(2.))
                            .left(px(2. + x - wider / 2.))
                            .w(px(width))
                            .h(px(THUMB))
                            .rounded_full()
                            .bg(if on { look.control_thumb_on } else { look.control_thumb })
                            .shadow(resting())
                            .transition_colors(duration::STANDARD),
                    )
                    .children(ring),
            )
            .children(self.label)
    }
}
