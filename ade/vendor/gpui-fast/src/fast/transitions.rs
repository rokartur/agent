//! Agent's addition: CSS `transition` of what an element paints. Its background, border, text color and opacity move to
//! what its state asks for (hover, press, focus, or a change of the style itself) instead of jumping there. Its `scale`
//! goes with it at a pace of its own: down with a press, and back on a spring.

use crate::{App, Fill, Hsla, Rgba, Role, Style, Window};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

/// In milliseconds.
static DEFAULT: AtomicU32 = AtomicU32::new(0);

/// How long the colors of controls take to a new value where nothing else is said, as a page's stylesheet has a
/// `transition` for all its buttons, links, fields and rows. None without it.
pub fn set_default_transition(lasts: Duration) {
    DEFAULT.store(lasts.as_millis() as u32, Ordering::Relaxed);
}

/// What [`set_default_transition`] said, for an element with this role.
pub(crate) fn of_role(role: Option<Role>) -> Option<Duration> {
    let control = matches!(
        role?,
        Role::Link
            | Role::Button
            | Role::DefaultButton
            | Role::DisclosureTriangle
            | Role::TextInput
            | Role::MultilineTextInput
            | Role::SearchInput
            | Role::ComboBox
            | Role::EditableComboBox
            | Role::Tab
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::ListBoxOption
            | Role::Switch
            | Role::CheckBox
            | Role::RadioButton
            | Role::TreeItem
            | Role::GridCell
            | Role::Row
    );
    let lasts = DEFAULT.load(Ordering::Relaxed);
    (control && lasts > 0).then(|| Duration::from_millis(lasts.into()))
}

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

/// How a pressed element gets its [`Styled::scale`](crate::Styled::scale) and leaves it again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PressPace {
    /// As a button of the web's `motion` library.
    #[default]
    Tap,
    /// A CSS `transition`: down for this long, the colors as well where they are said to, and back on `--ease-spring`.
    Eased {
        /// The way down.
        down: Duration,
        /// How long colors take while it is down, when not as long as else.
        colors: Option<Duration>,
    },
    /// The same `--ease-standard` both ways.
    Even(Duration),
}

/// `--ease-spring` and `--duration-spring`.
const SPRING: [f32; 37] = [
    0., 0.0213, 0.0739, 0.1443, 0.2235, 0.305, 0.3849, 0.4606, 0.5305, 0.594, 0.6508, 0.7011, 0.7452, 0.7836, 0.8168, 0.8454, 0.8699, 0.8907, 0.9084, 0.9234, 0.9361, 0.9467, 0.9557, 0.9632, 0.9694,
    0.9747, 0.979, 0.9826, 0.9857, 0.9882, 0.9902, 0.992, 0.9934, 0.9946, 0.9955, 0.9963, 1.,
];
const RETURN: Duration = Duration::from_millis(180);

fn spring(progress: f32) -> f32 {
    let at = progress.clamp(0., 1.) * (SPRING.len() - 1) as f32;
    let index = (at as usize).min(SPRING.len() - 2);
    SPRING[index] + (SPRING[index + 1] - SPRING[index]) * (at - index as f32)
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

/// Between two colors as CSS has it for those of the web interface, which are written in `oklch`: in Oklab, each weighed
/// by its alpha.
fn mix(from: Hsla, to: Hsla, at: f32) -> Hsla {
    if from == to {
        return to;
    }
    let (a, b) = (Rgba::from(from), Rgba::from(to));
    let alpha = a.a + (b.a - a.a) * at;
    if alpha <= 0. {
        return Hsla { a: 0., ..to };
    }
    let (x, y) = (to_oklab(a), to_oklab(b));
    let [l, m, n] = std::array::from_fn(|part| (x[part] * a.a + (y[part] * b.a - x[part] * a.a) * at) / alpha);
    Rgba { a: alpha, ..from_oklab([l, m, n]) }.into()
}

fn to_oklab(Rgba { r, g, b, .. }: Rgba) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|channel| if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

fn from_oklab([lightness, a, b]: [f32; 3]) -> Rgba {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let red = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
    let green = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
    let blue = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;
    let [r, g, b] = [red, green, blue].map(|channel| if channel <= 0.0031308 { channel * 12.92 } else { 1.055 * channel.powf(1. / 2.4) - 0.055 }.clamp(0., 1.));
    Rgba { r, g, b, a: 1. }
}

/// One element's transition, kept in its state.
pub(crate) struct Moving {
    paint: Way<Paint>,
    scale: Way<f32>,
}

/// What moves, from where, since when and for how long.
struct Way<T> {
    from: T,
    to: T,
    since: Instant,
    lasts: Duration,
    /// Where it would have come from had it not been turned back on the way, and how much of its time it takes: a CSS
    /// transition that is turned back takes as long as it has been under way.
    back: T,
    share: f32,
}

impl<T: Copy + PartialEq> Way<T> {
    fn new(at: T, now: Instant) -> Way<T> {
        Way { from: at, to: at, since: now, lasts: Duration::ZERO, back: at, share: 1. }
    }

    /// Where it is on its way to `to`, or none once it is there. One that begins now takes `lasts`, and `turns` says
    /// whether it is shorter when it is turned back. `ease` is for the way to what it is given.
    fn towards(&mut self, to: T, now: Instant, lasts: Duration, turns: bool, ease: impl Fn(T, f32) -> f32, between: impl Fn(T, T, f32) -> T) -> Option<T> {
        let passed = |way: &Way<T>| now.saturating_duration_since(way.since).as_secs_f32() / (way.lasts.as_secs_f32() * way.share).max(f32::MIN_POSITIVE);
        if self.to != to {
            let at = passed(self);
            let (mut from, mut back, mut share) = (self.to, self.to, 1.);
            if at < 1. {
                let done = ease(self.to, at);
                from = between(self.from, self.to, done);
                if turns && self.back == to {
                    share = (done * self.share + 1. - self.share).abs().clamp(0., 1.);
                } else {
                    back = from;
                }
            }
            *self = Way { from, to, since: now, lasts, back, share };
        }
        let at = passed(self);
        (!self.lasts.is_zero() && at < 1. && self.from != to).then(|| between(self.from, to, ease(to, at)))
    }
}

/// Puts on `style` what is painted now on the way to it.
pub(crate) fn apply(moving: &mut Option<Moving>, lasts: Duration, pace: PressPace, style: &mut Style, window: &mut Window, cx: &App) {
    let now = cx.background_executor().now();
    let (paint, (scale, origin)) = (Paint::of(style), style.scale.unwrap_or((1., crate::point(0.5, 0.5))));
    let moving = moving.get_or_insert_with(|| Moving { paint: Way::new(paint, now), scale: Way::new(scale, now) });
    let down = scale < 1.;
    let (mut lasts, mut scales) = match pace {
        PressPace::Tap => (lasts, if down { PRESS } else { BACK }),
        PressPace::Eased { colors: Some(colors), down: scales } if down => (colors, scales),
        PressPace::Eased { down: scales, .. } => (lasts, if down { scales } else { RETURN }),
        PressPace::Even(scales) => (lasts, scales),
    };
    if cx.reduce_motion() {
        style.scale = None;
        (lasts, scales) = (Duration::ZERO, Duration::ZERO);
    }
    let curve = |to: f32, at: f32| match pace {
        PressPace::Tap => press(at, to >= 1.),
        PressPace::Eased { .. } if to >= 1. => spring(at),
        _ => ease(at),
    };
    let scaled = moving.scale.towards(scale, now, scales, pace != PressPace::Tap, curve, |from, to, at| from + (to - from) * at);
    if let Some(scale) = scaled {
        style.scale = Some((scale, origin));
    }
    let painted = moving.paint.towards(paint, now, lasts, true, |_, at| ease(at), Paint::between);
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
            way.towards(to, start + Duration::from_millis(ms), if to < 1. { PRESS } else { BACK }, false, |to, at| press(at, to >= 1.), |from, to, at| from + (to - from) * at)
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
    fn one_turned_back_takes_as_long_as_it_was_under_way() {
        let start = Instant::now();
        let mut way = Way::new(0., start);
        let mut at = |to: f32, ms: u64| way.towards(to, start + Duration::from_millis(ms), Duration::from_millis(100), true, |_, at| at, |from, to, at| from + (to - from) * at);
        assert_eq!(at(1., 0), Some(0.));
        assert!((at(0., 40).unwrap() - 0.4).abs() < 1e-4);
        assert!((at(0., 60).unwrap() - 0.2).abs() < 1e-4);
        assert_eq!(at(0., 81), None);
    }

    #[test]
    fn a_color_comes_out_of_nothing_without_turning_grey() {
        let red: Hsla = rgb(0xff0000).into();
        let half = Rgba::from(mix(hsla(0., 0., 0., 0.), red, 0.5));
        assert!(half.r > 0.99 && half.g < 0.01 && (half.a - 0.5).abs() < 0.01, "{half:?}");
    }
}
