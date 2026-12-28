//! The web's motion tokens, `lib/motion.ts` of @rokartur/ui: its springs, its curves, and content that changes in place.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{Easing, ElementExt as _, LinearStop, Transition, transition};
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, ElementId, Pixels, SharedString, SpringConfig, SpringState, Transformation, Window, canvas, div, percentage, px};

use super::{part, tabular};
use crate::look::{duration, look};

/// How a spring moves, by the period it swings with.
#[derive(Clone, Copy)]
pub struct Spring {
    response: Duration,
    damping: f32,
    epsilon: f32,
    travel: bool,
}

impl Spring {
    pub const fn new(response: Duration) -> Spring {
        Spring { response, damping: 1., epsilon: 0.001, travel: true }
    }

    /// Below 1 it goes too far and comes back.
    pub const fn with_damping(self, damping: f32) -> Spring {
        Spring { damping, ..self }
    }

    /// How close to its target it stops, in the target's units.
    pub const fn with_epsilon(self, epsilon: f32) -> Spring {
        Spring { epsilon, ..self }
    }

    /// False has it stand at its target, as while the pointer drags it.
    pub const fn with_travel(self, travel: bool) -> Spring {
        Spring { travel, ..self }
    }
}

/// The kit's own keeps the target of a change taken back before a frame passed,
/// and jumps there on the next one after a rest.
pub fn spring(id: impl Into<ElementId>, target: f32, policy: Spring, window: &mut Window, cx: &mut App) -> f32 {
    let now = cx.background_executor().now();
    let still = SpringState { position: target, velocity: 0. };
    let kept = window.use_keyed_state(id, cx, |_, _| (still, target, now));
    let (state, governed_by, at) = *kept.read(cx);
    if state == still && governed_by == target {
        return target;
    }
    let frequency = std::f32::consts::TAU / policy.response.as_secs_f32();
    let config = SpringConfig::new(frequency * frequency, 2. * policy.damping * frequency, 1.);
    let moved = config.step(state, governed_by, now.saturating_duration_since(at).as_secs_f32());
    let stands = cx.reduce_motion() || !policy.travel || config.is_settled(moved, target, policy.epsilon);
    let next = if stands { still } else { moved };
    kept.update(cx, |kept, _| *kept = (next, target, now));
    if !stands {
        window.request_animation_frame();
    }
    next.position
}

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
/// What `motion` takes for a duration alone.
pub const EASE_OUT: [f32; 4] = [0., 0., 0.58, 1.];
pub const STANDARD: [f32; 4] = [0.2, 0., 0., 1.];
pub const EXIT: [f32; 4] = [0.4, 0., 0.2, 1.];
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

/// An icon that turns with what it stands for, such as the chevron of something that folds.
#[derive(IntoElement)]
pub struct Turning {
    id: ElementId,
    icon: Icon,
    /// In parts of a whole turn.
    to: f32,
    lasts: Duration,
    curve: [f32; 4],
}

impl Turning {
    /// Turned by `to` parts of a whole turn, `transition-transform`.
    pub fn new(id: impl Into<ElementId>, icon: Icon, to: f32) -> Turning {
        Turning { id: id.into(), icon, to, lasts: duration::FAST, curve: STANDARD }
    }

    pub fn lasts(mut self, lasts: Duration, curve: [f32; 4]) -> Turning {
        (self.lasts, self.curve) = (lasts, curve);
        self
    }
}

impl RenderOnce for Turning {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let at = transition(self.id, self.to, Transition::new(self.lasts).easing(easing(self.curve)), window, cx);
        self.icon.transform(Transformation::rotate(percentage(at.rem_euclid(1.))))
    }
}

/// Where a change that began `elapsed` ago and takes `lasts` stands, 0 to 1.
pub fn along(elapsed: Duration, lasts: Duration, curve: [f32; 4]) -> f32 {
    easing(curve).sample((elapsed.as_secs_f32() / lasts.as_secs_f32()).min(1.))
}

/// How long ago something was drawn for the first time, for what it does as it comes. With `later` its start is there for
/// a frame, as `data-starting-style` of the web's panels is. Keeps the window drawing until `lasts` is over.
pub fn entering(id: impl Into<ElementId>, later: bool, lasts: Duration, window: &mut Window, cx: &mut App) -> Duration {
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(id.into(), cx, |_, _| (now, (!later).then_some(now)));
    if look(cx).reduced_motion {
        return lasts;
    }
    let (first, mut since) = *state.read(cx);
    if since.is_none() && now > first {
        since = Some(now);
        state.update(cx, |state, _| state.1 = since);
    }
    let elapsed = since.map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
    if elapsed < lasts {
        window.request_animation_frame();
    }
    elapsed
}

/// A height that follows `to` on `spring.smooth`. The page measures its content once that is laid out, and starts a frame
/// later.
pub fn follows(id: impl Into<ElementId>, to: f32, window: &mut Window, cx: &mut App) -> f32 {
    let id = id.into();
    if look(cx).reduced_motion {
        return to;
    }
    let heard = window.use_keyed_state(part(&id, "heard"), cx, |_, _| to);
    let goal = heard.update(cx, |heard, _| std::mem::replace(heard, to));
    if goal != to {
        window.request_animation_frame();
    }
    spring(id, goal, SMOOTH.with_epsilon(0.1), window, cx)
}

/// `useSizeMorph`: a box that gets as high as its content over `lasts` when that changed, which `key` says, and is cut at
/// its foot meanwhile. One that is lower than the box stands in its middle. A content that is higher for another reason, such as a narrower window, is so at once.
pub fn morph(id: impl Into<ElementId>, key: SharedString, lasts: Duration, content: impl IntoElement, window: &mut Window, cx: &mut App) -> Div {
    struct Sized {
        key: SharedString,
        high: f32,
        /// Since when, from where, and to where once the new content is laid out.
        moves: Option<(std::time::Instant, f32, Option<f32>)>,
    }
    const LEAVES: [f32; 4] = [0.16, 1., 0.3, 1.];
    let now = cx.background_executor().now();
    let still = look(cx).reduced_motion;
    let state = window.use_keyed_state(id.into(), cx, |_, _| Sized { key: key.clone(), high: 0., moves: None });
    let shown = state.update(cx, |state, _| {
        let at = state.moves.map(|(since, from, to)| (now.saturating_duration_since(since), from, to));
        let mut shown = at.filter(|(elapsed, ..)| *elapsed < lasts).map(|(elapsed, from, to)| to.map_or(from, |to| from + (to - from) * along(elapsed, lasts, LEAVES)));
        if state.key != key {
            state.key = key;
            shown = Some(shown.unwrap_or(state.high)).filter(|high| *high > 0. && !still);
            state.moves = shown.map(|from| (now, from, None));
        } else if shown.is_none() {
            state.moves = None;
        }
        shown
    });
    if shown.is_some() {
        window.request_animation_frame();
    }
    let inside = div().flex_none().w_full().my_auto().child(content).on_prepaint(move |bounds, window, cx| {
        let high = window.exact_bounds(bounds).size.height.into();
        state.update(cx, |state, _| {
            state.high = high;
            if let Some((_, from, to @ None)) = &mut state.moves {
                if (*from - state.high).abs() < 0.5 {
                    state.moves = None;
                } else {
                    *to = Some(state.high);
                }
            }
        });
    });
    div().flex().flex_col().w_full().min_w_0().when_some(shown, |outside, high| outside.h(px(high)).overflow_hidden()).child(inside)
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

/// One of the things that come and go in [`present`].
pub struct Present<T> {
    pub key: SharedString,
    pub item: T,
    pub there: bool,
    /// How visible it is, 0 to 1, and how far from its place.
    pub seen: f32,
    pub away: f32,
}

/// `AnimatePresence`: what is there, and what was and is still on its way out. `pose` says how visible one is, and how far
/// from its place, so long after it came or, with `false`, left, from where it was then; one that comes begins at `start`.
/// The first ones are there at once.
pub fn present<T: Clone + 'static>(
    id: impl Into<ElementId>,
    items: Vec<(SharedString, T)>,
    start: f32,
    pose: impl Fn(bool, Duration, (f32, f32)) -> (f32, f32),
    window: &mut Window,
    cx: &mut App,
) -> Vec<Present<T>> {
    struct One<T> {
        key: SharedString,
        item: T,
        there: bool,
        moves: Option<(std::time::Instant, (f32, f32))>,
    }
    let now = cx.background_executor().now();
    let reduced = look(cx).reduced_motion;
    let state = window.use_keyed_state(id.into(), cx, |_, _| None::<Vec<One<T>>>);
    let at = |one: &One<T>| one.moves.map_or((1., 0.), |(since, from)| pose(one.there, now.saturating_duration_since(since), from));
    let (all, moving) = state.update(cx, |state, _| {
        let first = state.is_none();
        let ones = state.get_or_insert_default();
        for one in ones.iter_mut().filter(|one| one.there && !items.iter().any(|(key, _)| *key == one.key)) {
            one.moves = Some((now, at(one)));
            one.there = false;
        }
        for (key, item) in items {
            match ones.iter_mut().find(|one| one.key == key) {
                Some(one) => {
                    one.item = item;
                    if !one.there {
                        one.moves = Some((now, at(one)));
                        one.there = true;
                    }
                }
                None => ones.push(One { key, item, there: true, moves: (!first).then_some((now, (0., start))) }),
            }
        }
        ones.retain(|one| one.there || !reduced && at(one).0 > 0.);
        for one in ones.iter_mut().filter(|one| one.there) {
            let (seen, away) = at(one);
            if reduced || seen >= 1. && away.abs() < 0.01 {
                one.moves = None;
            }
        }
        let all: Vec<_> = ones.iter().map(|one| (one.key.clone(), one.item.clone(), one.there, at(one))).collect();
        (all, ones.iter().any(|one| one.moves.is_some()))
    });
    if moving {
        window.request_animation_frame();
    }
    all.into_iter().map(|(key, item, there, (seen, away))| Present { key, item, there, seen, away }).collect()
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

    /// Where it goes.
    pub fn end(&self) -> f32 {
        self.to
    }

    /// Where it is at `now`, and whether it has arrived.
    pub fn at(&self, now: std::time::Instant) -> (f32, bool) {
        let elapsed = now.saturating_duration_since(self.since);
        (self.from + (self.to - self.from) * along(elapsed, duration::CONSIDERED, IN_OUT), elapsed >= duration::CONSIDERED)
    }
}

/// `motionTokens.blur`, in px.
pub const SUBTLE: f32 = 2.;
pub const SOFT: f32 = 4.;

/// How the old wording of a text leaves, in what time and how far up in em, and along what the new one comes.
#[derive(Clone, Copy)]
pub struct Leaves {
    pub lasts: Duration,
    pub away: f32,
    pub comes: [f32; 4],
}

pub const LEAVES: Leaves = Leaves { lasts: duration::FAST, away: 0.3, comes: ENTER };

/// A text whose new wording comes up in place of the old one, which leaves upwards. `size` is its font's.
pub fn crossfade<E: IntoElement>(id: impl Into<ElementId>, text: &SharedString, size: f32, leaves: Leaves, draw: impl Fn(SharedString) -> E, window: &mut Window, cx: &mut App) -> Div {
    let swap = swapped(id, text, duration::STANDARD, window, cx);
    let come = swap.as_ref().map_or(1., |(_, elapsed)| along(*elapsed, duration::STANDARD, leaves.comes));
    let was = swap.filter(|(_, elapsed)| *elapsed < leaves.lasts).map(|(was, elapsed)| (was, along(elapsed, leaves.lasts, STANDARD)));
    div()
        .relative()
        .children(was.map(|(was, gone)| div().absolute().top_0().left_0().w_full().translate(px(0.), px(-leaves.away * size * gone)).fade_blurred(1. - gone, px(SUBTLE * gone)).child(draw(was))))
        .child(div().relative().translate(px(0.), px(0.3 * size * (1. - come))).fade_blurred(come, px(SOFT * (1. - come))).child(draw(text.clone())))
}

/// How long an icon takes to change into another.
const SWAP: Duration = Duration::from_millis(250);

/// How far a spring that settles in `visual` to the eye has come after `elapsed`.
pub fn sprung(elapsed: Duration, visual: Duration) -> f32 {
    let turned = std::f32::consts::TAU / 1.2 * elapsed.as_secs_f32() / visual.as_secs_f32();
    1. - (1. + turned) * (-turned).exp()
}

/// `spring.snappy` as a curve over [`SNAPPY_LASTS`], for what a transition moves.
pub fn snappy_curve() -> Easing {
    let stop = |at: u64| LinearStop::new(if at == 100 { 1. } else { sprung(SNAPPY_LASTS * at as u32 / 100, Duration::from_millis(160)) });
    Easing::linear_stops((0..=100).map(stop)).expect("the stops are numbers")
}

pub const SNAPPY_LASTS: Duration = Duration::from_millis(400);

/// An icon that grows out of a blur while the one before it shrinks into one, over the same place. `key` says which one
/// it is, and `comes` along what it gets visible.
pub fn swap_icon<E: IntoElement>(id: impl Into<ElementId>, key: &SharedString, comes: [f32; 4], draw: impl Fn(&SharedString) -> E, window: &mut Window, cx: &mut App) -> Div {
    let place = || div().flex().items_center().justify_center();
    let Some((was, elapsed)) = swapped(id, key, SWAP, window, cx) else { return place().child(draw(key)) };
    let (come, grown) = (along(elapsed, duration::FAST, comes), sprung(elapsed, Duration::from_millis(160)));
    let gone = (elapsed < duration::FAST).then(|| along(elapsed, duration::FAST, STANDARD));
    let old = gone.map(|gone| place().absolute().inset_0().scale(1. - 0.4 * gone).fade_blurred(1. - gone, px(SUBTLE * gone)).child(draw(&was)));
    div().relative().children(old).child(place().scale(0.6 + 0.4 * grown).fade_blurred(come, px(SUBTLE * (1. - come))).child(draw(key)))
}

/// How a digit's wheel comes to its new place.
#[derive(Clone, Copy)]
pub enum Wheels {
    /// As in `RollingNumber`.
    Sprung,
    /// As in `AnimatedCounter`.
    Eased,
}

/// A number whose digits turn to their new values like wheels, the way the whole number went; a digit is gone when it is
/// `1 / fades` of the font's `size` from its place.
#[allow(clippy::too_many_arguments)]
pub fn wheels(id: ElementId, value: f64, written: &str, size: f32, line: f32, fades: f32, turning: Wheels, window: &mut Window, cx: &mut App) -> Div {
    struct Wheel {
        digit: u32,
        target: f32,
    }
    struct Last {
        value: f64,
        up: bool,
        /// What shows, from the right: a place counts from there, so that a number that grows a digit keeps the wheels it
        /// has. Those that leave stay until they are closed.
        shown: Vec<char>,
    }
    let chars: Vec<char> = written.chars().rev().collect();
    let last = window.use_keyed_state(part(&id, "value"), cx, |_, _| Last { value, up: true, shown: chars.clone() });
    if last.read(cx).value != value {
        last.update(cx, |last, _| (last.up, last.value) = (value >= last.value, value));
    }
    let up = last.read(cx).up;
    let known = if look(cx).reduced_motion { chars.len() } else { last.read(cx).shown.len() };
    let mut shown = places(&chars, &last.read(cx).shown);
    let mut parts = Vec::new();
    for (place, char) in shown.clone().into_iter().enumerate() {
        let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), (place + 1).to_string().into());
        // A new place is closed at first, and opens from the next frame on.
        let target = if place < chars.len() && place < known { 1. } else { 0. };
        let open = spring(part(&id, "open"), target, MORPH.with_epsilon(0.002), window, cx);
        if place >= chars.len() && (open <= 0. || look(cx).reduced_motion) {
            shown.truncate(place);
            break;
        }
        let glyph = match char.to_digit(10) {
            None => SharedString::from(char.to_string()).into_any_element(),
            Some(digit) => {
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
                    Wheels::Sprung => spring(part(&id, "turn"), target, SMOOTH.with_epsilon(0.002), window, cx),
                    Wheels::Eased => transition(part(&id, "turn"), target, Transition::new(ROLL).easing(easing(STANDARD)), window, cx),
                };
                if at == target {
                    SharedString::from(char.to_string()).into_any_element()
                } else {
                    let glyphs = [at.floor(), at.ceil()].map(|glyph| {
                        let away = glyph - at;
                        div().absolute().left_0().top(px(away * size)).opacity((1. - fades * away.abs()).max(0.)).child(SharedString::from((glyph.rem_euclid(10.) as u32).to_string()))
                    });
                    div().relative().child(div().opacity(0.).child("0")).children(glyphs).into_any_element()
                }
            }
        };
        if open == 1. {
            parts.push(glyph);
            continue;
        }
        let width = window.use_keyed_state(part(&id, "width"), cx, |_, _| Rc::<Cell<Pixels>>::default()).read(cx).clone();
        let measured = width.clone();
        let measure = canvas(move |bounds, _, _| measured.set(bounds.size.width), |_, (), _, _| {}).absolute().top_0().left_0().size_full();
        let inside = div().relative().flex().flex_none().child(glyph).child(measure);
        parts.push(div().flex().flex_none().overflow_x_hidden().w(width.get() * open.max(0.)).opacity(open.clamp(0., 1.)).child(inside).into_any_element());
    }
    if last.read(cx).shown != shown {
        last.update(cx, |last, cx| {
            last.shown = shown;
            cx.notify();
        });
    }
    div().flex().flex_none().line_height(px(line)).whitespace_nowrap().font_features(tabular()).children(parts.into_iter().rev())
}

/// The characters of a number and, left of them, those of a longer one before it that still leave. Both from the right.
fn places(now: &[char], shown: &[char]) -> Vec<char> {
    now.iter().chain(shown.iter().skip(now.len())).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shorter_number_keeps_the_places_that_leave() {
        let from_right = |text: &str| text.chars().rev().collect::<Vec<_>>();
        assert_eq!(places(&from_right("999"), &from_right("1,000")), from_right("1,999"));
        assert_eq!(places(&from_right("1,000"), &from_right("999")), from_right("1,000"));
    }
}
