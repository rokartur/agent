//! The web's motion tokens, `lib/motion.ts` of @rokartur/ui: its springs, its curves, and content that changes in place.

use std::time::Duration;

use gpui_kit::base::{Easing, LinearStop, Spring, Transition, spring, transition};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, SharedString, Window, div, px};

use super::{part, tabular};
use crate::look::{duration, look};

/// The web gives a spring the time it seems to take, which is 1/1.2 of its period.
const fn spring_of(visual_ms: u64) -> Spring {
    Spring::new(Duration::from_micros(visual_ms * 1200)).with_epsilon(0.01)
}

pub const SNAPPY: Spring = spring_of(160);
pub const SMOOTH: Spring = spring_of(200);
pub const MORPH: Spring = spring_of(210);
/// The ring of a chosen card, the only one that goes a little too far.
pub const GLIDE: Spring = spring_of(294).with_damping(0.86);

/// `motionTokens.duration.roll`.
const ROLL: Duration = Duration::from_millis(320);

/// CSS's own `ease`, of a transition that names none.
pub const EASE: [f32; 4] = [0.25, 0.1, 0.25, 1.];
pub const ENTER: [f32; 4] = [0.23, 1., 0.32, 1.];
pub const STANDARD: [f32; 4] = [0.2, 0., 0., 1.];
pub const IN_OUT: [f32; 4] = [0.65, 0., 0.25, 1.];

pub fn easing([x1, y1, x2, y2]: [f32; 4]) -> Easing {
    Easing::cubic_bezier(x1, y1, x2, y2).expect("the curves here run from 0 to 1")
}

/// `--ease-spring`, for what the web moves with a CSS transition.
pub fn spring_curve() -> Easing {
    const STOPS: [f32; 37] = [
        0., 0.0213, 0.0739, 0.1443, 0.2235, 0.305, 0.3849, 0.4606, 0.5305, 0.594, 0.6508, 0.7011, 0.7452, 0.7836, 0.8168, 0.8454, 0.8699, 0.8907, 0.9084, 0.9234, 0.9361, 0.9467, 0.9557, 0.9632,
        0.9694, 0.9747, 0.979, 0.9826, 0.9857, 0.9882, 0.9902, 0.992, 0.9934, 0.9946, 0.9955, 0.9963, 1.,
    ];
    Easing::linear_stops(STOPS.map(LinearStop::new)).expect("the stops are numbers")
}

/// Where a change that began `elapsed` ago and takes `lasts` stands, 0 to 1.
pub fn along(elapsed: Duration, lasts: Duration, curve: [f32; 4]) -> f32 {
    easing(curve).sample((elapsed.as_secs_f32() / lasts.as_secs_f32()).min(1.))
}

/// Content that has just changed to `now`: what it was, and how long ago. None at rest, on the first showing, and with
/// reduced motion. Keeps the window drawing until `lasts` is over.
pub fn swapped(id: impl Into<ElementId>, now: &SharedString, lasts: Duration, window: &mut Window, cx: &mut App) -> Option<(SharedString, Duration)> {
    struct Shown {
        now: SharedString,
        was: Option<(SharedString, std::time::Instant)>,
    }
    let time = cx.background_executor().now();
    let state = window.use_keyed_state(id.into(), cx, |_, _| Shown { now: now.clone(), was: None });
    if state.read(cx).now != *now {
        state.update(cx, |shown, _| shown.was = Some((std::mem::replace(&mut shown.now, now.clone()), time)));
    }
    let (was, since) = state.read(cx).was.clone()?;
    let elapsed = time.saturating_duration_since(since);
    if elapsed >= lasts || look(cx).reduced_motion {
        state.update(cx, |shown, _| shown.was = None);
        return None;
    }
    window.request_animation_frame();
    Some((was, elapsed))
}

/// A scroll on its way, as `behavior: "smooth"` in the web.
#[derive(Clone, Copy)]
pub struct Glide {
    from: f32,
    to: f32,
    since: std::time::Instant,
}

impl Glide {
    pub fn new(from: f32, to: f32, since: std::time::Instant) -> Glide {
        Glide { from, to, since }
    }

    /// Where it is at `now`, and whether it has arrived.
    pub fn at(&self, now: std::time::Instant) -> (f32, bool) {
        let elapsed = now.saturating_duration_since(self.since);
        (self.from + (self.to - self.from) * along(elapsed, duration::CONSIDERED, IN_OUT), elapsed >= duration::CONSIDERED)
    }
}

/// A text whose new wording comes up in place of the old one, which leaves upwards. `size` is its font's.
pub fn crossfade<E: IntoElement>(id: impl Into<ElementId>, text: &SharedString, size: f32, draw: impl Fn(SharedString) -> E, window: &mut Window, cx: &mut App) -> Div {
    let (come, was) = match swapped(id, text, duration::STANDARD, window, cx) {
        Some((was, elapsed)) => (along(elapsed, duration::STANDARD, ENTER), Some((was, along(elapsed, duration::FAST, STANDARD)))),
        None => (1., None),
    };
    let away = 0.3 * size;
    div()
        .relative()
        .children(was.map(|(was, gone)| div().absolute().left_0().w_full().top(px(-away * gone)).opacity(1. - gone).child(draw(was))))
        .child(div().relative().top(px(away * (1. - come))).opacity(come).child(draw(text.clone())))
}

/// How a digit's wheel comes to its new place.
#[derive(Clone, Copy)]
pub enum Turning {
    /// As in `RollingNumber`.
    Sprung,
    /// As in `AnimatedCounter`.
    Eased,
}

/// A number whose digits turn to their new values like wheels, the way the whole number went; a digit is gone when it is
/// `1 / fades` of the font's `size` from its place.
#[allow(clippy::too_many_arguments)]
pub fn wheels(id: ElementId, value: f64, written: &str, size: f32, line: f32, fades: f32, turning: Turning, window: &mut Window, cx: &mut App) -> Div {
    struct Wheel {
        digit: u32,
        target: f32,
    }
    let last = window.use_keyed_state(part(&id, "value"), cx, |_, _| (value, true));
    if last.read(cx).0 != value {
        last.update(cx, |last, _| *last = (value, value >= last.0));
    }
    let up = last.read(cx).1;
    let count = written.chars().count();
    let chars: Vec<AnyElement> = written
        .chars()
        .enumerate()
        .map(|(index, char)| {
            let Some(digit) = char.to_digit(10) else { return SharedString::from(char.to_string()).into_any_element() };
            // A place counts from the right, so that a number that grows a digit keeps the wheels it has.
            let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), (count - index).to_string().into());
            let wheel = window.use_keyed_state(id.clone(), cx, |_, _| Wheel { digit, target: digit as f32 });
            if wheel.read(cx).digit != digit {
                wheel.update(cx, |wheel, _| {
                    let steps = if up { (digit + 10 - wheel.digit) % 10 } else { (wheel.digit + 10 - digit) % 10 };
                    wheel.target += if up { steps as f32 } else { -(steps as f32) };
                    wheel.digit = digit;
                });
            }
            let target = wheel.read(cx).target;
            let at = match turning {
                Turning::Sprung => spring(part(&id, "turn"), target, SMOOTH.with_epsilon(0.002), window, cx),
                Turning::Eased => transition(part(&id, "turn"), target, Transition::new(ROLL).easing(easing(STANDARD)), window, cx),
            };
            if at == target {
                return SharedString::from(char.to_string()).into_any_element();
            }
            let glyphs = [at.floor(), at.ceil()].map(|glyph| {
                let away = glyph - at;
                div().absolute().left_0().top(px(away * size)).opacity((1. - fades * away.abs()).max(0.)).child(SharedString::from((glyph.rem_euclid(10.) as u32).to_string()))
            });
            div().relative().child(div().opacity(0.).child("0")).children(glyphs).into_any_element()
        })
        .collect();
    div().flex().flex_none().line_height(px(line)).whitespace_nowrap().font_features(tabular()).children(chars)
}
