//! Agent's addition: CSS `transition` of what an element paints. Its background, border, text color and opacity move to
//! what its state asks for (hover, press, focus, or a change of the style itself) instead of jumping there.

use crate::{App, Fill, Hsla, Rgba, Style, Window};
use std::time::{Duration, Instant};

/// `--ease-standard`, `cubic-bezier(0.2, 0, 0, 1)`, that every color transition of the web interface uses.
fn ease(progress: f32) -> f32 {
    let curve = |a: f32, b: f32, t: f32| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..16 {
        let middle = (low + high) / 2.;
        if curve(0.2, 0., middle) < progress { low = middle } else { high = middle }
    }
    curve(0., 1., (low + high) / 2.)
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
    from: Paint,
    to: Paint,
    since: Instant,
}

/// Puts on `style` what is painted now on the way to it.
pub(crate) fn apply(moving: &mut Option<Moving>, lasts: Duration, style: &mut Style, window: &mut Window, cx: &App) {
    let to = Paint::of(style);
    let now = cx.background_executor().now();
    let Some(moving) = moving else {
        *moving = Some(Moving { from: to, to, since: now });
        return;
    };
    let at = |moving: &Moving| now.saturating_duration_since(moving.since).as_secs_f32() / lasts.as_secs_f32();
    if moving.to != to {
        let passed = at(moving);
        let from = if passed < 1. { moving.from.between(moving.to, ease(passed)) } else { moving.to };
        *moving = Moving { from, to, since: now };
    }
    let passed = at(moving);
    if passed >= 1. || moving.from == to {
        return;
    }
    if cx.reduce_motion() {
        moving.from = to;
        return;
    }
    moving.from.between(to, ease(passed)).write(style);
    window.request_animation_frame();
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
    fn a_color_comes_out_of_nothing_without_turning_grey() {
        let red: Hsla = rgb(0xff0000).into();
        let half = Rgba::from(mix(hsla(0., 0., 0., 0.), red, 0.5));
        assert!(half.r > 0.99 && half.g < 0.01 && (half.a - 0.5).abs() < 0.01, "{half:?}");
    }
}
