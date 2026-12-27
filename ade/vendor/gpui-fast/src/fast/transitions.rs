//! Agent's addition: CSS `transition` of what an element paints. Its background, border, text color and opacity move to
//! what its state asks for (hover, press, focus, or a change of the style itself) instead of jumping there. Its `scale`
//! goes with it at a pace of its own: down with a press, and back on a spring.

use crate::{App, Fill, Hsla, Rgba, Style, Window};
use std::time::{Duration, Instant};

/// `--ease-standard`, `cubic-bezier(0.2, 0, 0, 1)`, that every color transition of the web interface uses.
fn ease(progress: f32) -> f32 {
    bezier([0.2, 0., 0., 1.], progress)
}

fn bezier([x1, y1, x2, y2]: [f32; 4], progress: f32) -> f32 {
    let curve = |a: f32, b: f32, t: f32| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..16 {
        let middle = (low + high) / 2.;
        if curve(x1, x2, middle) < progress { low = middle } else { high = middle }
    }
    curve(y1, y2, (low + high) / 2.)
}

/// How long a press takes to make an element smaller, and the spring to bring it back.
const PRESS: Duration = Duration::from_millis(75);
const BACK: Duration = Duration::from_millis(250);

/// `--ease-press`, `cubic-bezier(0.3, 0.6, 0.3, 1)`, or the critically damped spring that takes 160 ms to the eye.
fn press(passed: f32, back: bool) -> f32 {
    if back {
        let turned = std::f32::consts::TAU / 0.192 * passed * BACK.as_secs_f32();
        return 1. - (1. + turned) * (-turned).exp();
    }
    bezier([0.3, 0.6, 0.3, 1.], passed)
}

#[derive(Clone, Copy, PartialEq)]
struct Paint {
    background: Option<Hsla>,
    border: Option<Hsla>,
    text: Option<Hsla>,
    opacity: f32,
}

impl Paint {
    fn of(style: &Style) -> Paint {
        Paint {
            // No background is a transparent one; a gradient does not move.
            background: match &style.background {
                None => Some(crate::transparent_black()),
                Some(Fill::Color(color)) => color.as_solid(),
            },
            border: style.border_color,
            text: style.text.color,
            opacity: style.opacity.unwrap_or(1.),
        }
    }

    fn between(self, to: Paint, at: f32) -> Paint {
        let color = |from: Option<Hsla>, to: Option<Hsla>| match (from, to) {
            (Some(from), Some(to)) => Some(mix(from, to, at)),
            _ => to,
        };
        Paint {
            background: color(self.background, to.background),
            border: color(self.border, to.border),
            text: color(self.text, to.text),
            opacity: self.opacity + (to.opacity - self.opacity) * at,
        }
    }

    fn write(self, style: &mut Style) {
        if let Some(color) = self.background {
            style.background = (color.a > 0.).then(|| color.into());
        }
        style.border_color = self.border;
        style.text.color = self.text;
        style.opacity = (self.opacity < 1.).then_some(self.opacity);
    }
}

/// Halfway between two colors as CSS has it: in sRGB, each weighed by its alpha.
fn mix(from: Hsla, to: Hsla, at: f32) -> Hsla {
    if from == to {
        return to;
    }
    let (a, b) = (Rgba::from(from), Rgba::from(to));
    let alpha = a.a + (b.a - a.a) * at;
    if alpha <= 0. {
        return Hsla { a: 0., ..to };
    }
    let part = |x: f32, y: f32| ((x * a.a + (y * b.a - x * a.a) * at) / alpha).clamp(0., 1.);
    Rgba { r: part(a.r, b.r), g: part(a.g, b.g), b: part(a.b, b.b), a: alpha }.into()
}

/// One element's transition, kept in its state.
pub(crate) struct Moving {
    paint: Way<Paint>,
    scale: Way<f32>,
}

/// What moves, from where and since when.
struct Way<T> {
    from: T,
    to: T,
    since: Instant,
}

impl<T: Copy + PartialEq> Way<T> {
    fn new(at: T, now: Instant) -> Way<T> {
        Way { from: at, to: at, since: now }
    }

    /// Where it is on its way to `to`, or none once it is there. `lasts` and `between` are for the way to what they are given.
    fn towards(&mut self, to: T, now: Instant, still: bool, lasts: impl Fn(T) -> Duration, between: impl Fn(T, T, f32) -> T) -> Option<T> {
        let passed = |way: &Way<T>| now.saturating_duration_since(way.since).as_secs_f32() / lasts(way.to).as_secs_f32();
        if self.to != to {
            let at = passed(self);
            let from = if at < 1. { between(self.from, self.to, at) } else { self.to };
            *self = Way { from, to, since: now };
        }
        if still {
            self.from = to;
        }
        let at = passed(self);
        (at < 1. && self.from != to).then(|| between(self.from, to, at))
    }
}

/// Puts on `style` what is painted now on the way to it.
pub(crate) fn apply(moving: &mut Option<Moving>, lasts: Duration, style: &mut Style, window: &mut Window, cx: &App) {
    let now = cx.background_executor().now();
    let (paint, (scale, origin)) = (Paint::of(style), style.scale.unwrap_or((1., crate::point(0.5, 0.5))));
    let moving = moving.get_or_insert_with(|| Moving { paint: Way::new(paint, now), scale: Way::new(scale, now) });
    let still = cx.reduce_motion();
    if still {
        style.scale = None;
    }
    let scaled = moving.scale.towards(scale, now, still, |to| if to < 1. { PRESS } else { BACK }, |from, to, at| from + (to - from) * press(at, to >= 1.));
    if let Some(scale) = scaled {
        style.scale = Some((scale, origin));
    }
    let painted = moving.paint.towards(paint, now, still, |_| lasts, |from, to, at| from.between(to, ease(at)));
    if let Some(paint) = painted {
        paint.write(style);
    }
    if scaled.is_some() || painted.is_some() {
        window.request_animation_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hsla, rgb};

    #[test]
    fn the_curve_is_the_webs() {
        for (at, value) in [(0., 0.), (0.25, 0.6), (0.5, 0.876), (1., 1.)] {
            assert!((ease(at) - value).abs() < 0.02, "{at}: {}", ease(at));
        }
    }

    #[test]
    fn a_press_goes_down_and_springs_back_from_where_it_is() {
        let start = Instant::now();
        let mut way = Way::new(1., start);
        let mut at = |to: f32, ms: u64| {
            way.towards(to, start + Duration::from_millis(ms), false, |to| if to < 1. { PRESS } else { BACK }, |from, to, at| from + (to - from) * press(at, to >= 1.))
        };
        assert_eq!(at(1., 0), None);
        assert!(at(0.9, 10).unwrap() > 0.999);
        let half = at(0.9, 40).unwrap();
        assert!(half > 0.9 && half < 0.95, "{half}");
        assert_eq!(at(1., 40), Some(half));
        assert!(at(1., 200).unwrap() > 0.995);
        assert_eq!(at(1., 300), None);
    }

    #[test]
    fn a_color_comes_out_of_nothing_without_turning_grey() {
        let red: Hsla = rgb(0xff0000).into();
        let half = Rgba::from(mix(hsla(0., 0., 0., 0.), red, 0.5));
        assert!(half.r > 0.99 && half.g < 0.01 && (half.a - 0.5).abs() < 0.01, "{half:?}");
    }
}
