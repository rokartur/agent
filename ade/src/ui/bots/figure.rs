//! A bot's figure on the screen (`bots-figure.tsx`), and the figures' shared turns: one timer has one of those at rest
//! blink or look around, and the pointer has those near it follow it.

use std::hash::{BuildHasher as _, Hasher as _};
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, DispatchPhase, ElementId, Entity, Global, Hsla, MouseMoveEvent, PathBuilder, Pixels, Point, SharedString, Task, WeakEntity, Window, canvas, div, point, px, white};

use super::figures::{BOX, points, tint};
use super::model::BotStatus;
use super::motion::{Actor, Affine, Eyes, Frame, Move, drawing, pose_of, resting_move};
use crate::look::look;

/// How near the pointer comes before a figure looks at it.
const NEAR: f64 = 170.;
/// Work alone is drawn at half the rate; a move gets every frame.
const WORK: Duration = Duration::from_millis(33);
/// The eyes go home this long after the pointer's last move.
const GONE: Duration = Duration::from_millis(2500);

/// A bot's figure. Its name is always beside it, so assistive tech skips the drawing. It is still, as in a line of
/// text, until `lives`.
#[derive(IntoElement)]
pub struct Figure {
    avatar: u32,
    size: f32,
    lives: Option<(ElementId, SharedString, BotStatus, bool)>,
}

impl Figure {
    pub fn new(avatar: u32, size: f32) -> Figure {
        Figure { avatar, size, lives: None }
    }

    /// Has the figure live by what its bot does; `asleep` when the bot is paused. `react` calls it by the bot's id.
    pub fn lives(mut self, id: impl Into<ElementId>, bot: impl Into<SharedString>, status: BotStatus, asleep: bool) -> Figure {
        self.lives = Some((id.into(), bot.into(), status, asleep));
        self
    }
}

impl RenderOnce for Figure {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (avatar, size) = (self.avatar, px(self.size));
        let Some((id, bot, status, asleep)) = self.lives else {
            let frame = drawing(&pose_of(avatar, BotStatus::Idle, false), 0.);
            return canvas(|_, _, _| (), move |bounds, _, window, _| paint(&frame, tint(avatar), bounds, window)).flex_none().size(size).into_any_element();
        };
        // Held in a shell, so that a frame of the figure draws the figure and not the whole view it stands in.
        struct Held(Entity<Living>);
        let held = window.use_keyed_state(id, cx, |_, cx| Held(cx.new(|cx| Living::new(bot, avatar, status, asleep, cx))));
        let living = held.read(cx).0.clone();
        living.update(cx, |living, cx| living.show(avatar, status, asleep, size, cx));
        living.into_any_element()
    }
}

/// From 0 to 1.
fn chance() -> f64 {
    std::hash::RandomState::new().build_hasher().finish() as f64 / u64::MAX as f64
}

/// A figure that lives by what its bot does.
struct Living {
    bot: SharedString,
    actor: Actor,
    size: Pixels,
    last: Instant,
    /// Where it was drawn last, and whether that was in sight.
    bounds: Bounds<Pixels>,
    seen: bool,
    frame: Option<Task<()>>,
    home: Option<Task<()>>,
}

impl Living {
    fn new(bot: SharedString, avatar: u32, status: BotStatus, asleep: bool, cx: &mut Context<Living>) -> Living {
        // From a start of its own, so that no two bots work as one; a still picture is always the same.
        let clock = if look(cx).reduced_motion { 0. } else { chance() * 5. };
        Troupe::join(cx.weak_entity(), cx);
        let last = cx.background_executor().now();
        Living { bot, actor: Actor::new(avatar, status, asleep, clock), size: px(0.), last, bounds: Bounds::default(), seen: true, frame: None, home: None }
    }

    fn show(&mut self, avatar: u32, status: BotStatus, asleep: bool, size: Pixels, cx: &mut Context<Living>) {
        if self.size == size && (self.actor.avatar, self.actor.status, self.actor.asleep) == (avatar, status, asleep) {
            return;
        }
        let still = look(cx).reduced_motion;
        self.size = size;
        cx.notify();
        let rested = self.moves();
        self.actor.become_now(avatar, status, asleep, still);
        if !rested && self.moves() {
            self.last = cx.background_executor().now();
        }
    }

    /// Whether frames are drawn for it now.
    fn moves(&self) -> bool {
        !self.actor.rests || self.actor.status == BotStatus::Working && self.seen
    }

    fn wake(&mut self, cx: &mut Context<Living>) {
        self.last = cx.background_executor().now();
        cx.notify();
    }

    fn play(&mut self, play: Move, cx: &mut Context<Living>) {
        self.actor.play(play);
        self.wake(cx);
    }

    /// The pointer moved, in the window's coordinates.
    fn pointer(&mut self, at: Point<Pixels>, cx: &mut Context<Living>) {
        let from = at - self.bounds.center();
        let (dx, dy) = (f64::from(from.x.as_f32()), f64::from(from.y.as_f32()));
        let rested = !self.moves();
        let near = dx.hypot(dy) < NEAR;
        if self.actor.follow(near.then_some((dx, dy))) && rested {
            self.wake(cx);
        }
        self.home = near.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(GONE).await;
                let _ = this.update(cx, |living, cx| {
                    if living.actor.follow(None) {
                        living.wake(cx);
                    }
                });
            })
        });
    }
}

impl Render for Living {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        if look(cx).reduced_motion {
            self.actor.settle();
        } else if self.moves() {
            let passed = now.saturating_duration_since(self.last).as_secs_f64() * 1000.;
            self.actor.step(passed.min(50.));
            self.last = now;
            if !self.actor.rests {
                self.frame = None;
                window.request_animation_frame();
            } else if self.moves() {
                self.frame = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(WORK).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }));
            }
        }
        let (frame, color, this) = (self.actor.frame(), tint(self.actor.avatar), cx.weak_entity());
        // The end to end tests ask what it does and whether it moves.
        let (does, moves) = (self.actor.status.key(), frame.figure);
        let draw = move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            paint(&frame, color, bounds, window);
            let seen = window.content_mask().bounds.intersects(&bounds);
            let _ = this.update(cx, |living, _| (living.bounds, living.seen) = (bounds, seen));
            let this = this.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && !look(cx).reduced_motion {
                    let _ = this.update(cx, |living, cx| living.pointer(event.position, cx));
                }
            });
        };
        let drawing = canvas(|_, _, _| (), draw).size_full();
        div().id("bots-figure").data("tag", "svg").data("width", f32::from(self.size)).data("does", does).data("transform", moves).flex_none().size(self.size).child(drawing)
    }
}

/// The figures that live, in every window, and the timer they share.
#[derive(Default)]
struct Troupe {
    figures: Vec<WeakEntity<Living>>,
    turns: Option<Task<()>>,
}

impl Global for Troupe {}

impl Troupe {
    fn join(figure: WeakEntity<Living>, cx: &mut App) {
        cx.default_global::<Troupe>().figures.push(figure);
        if cx.global::<Troupe>().turns.is_some() {
            return;
        }
        let turns = cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(900 + (chance() * 1600.) as u64)).await;
                if !cx.update(Troupe::turn) {
                    return;
                }
            }
        });
        cx.global_mut::<Troupe>().turns = Some(turns);
    }

    fn living(cx: &mut App) -> Vec<Entity<Living>> {
        let figures = &mut cx.default_global::<Troupe>().figures;
        figures.retain(|figure| figure.upgrade().is_some());
        figures.iter().filter_map(WeakEntity::upgrade).collect()
    }

    /// Has one figure at rest make a move; false once there is none left.
    fn turn(cx: &mut App) -> bool {
        let all = Troupe::living(cx);
        if all.is_empty() {
            cx.global_mut::<Troupe>().turns = None;
            return false;
        }
        if look(cx).reduced_motion {
            return true;
        }
        let ready = |figure: Entity<Living>| {
            let living = figure.read(cx);
            let play = (living.seen && living.actor.rests && !living.actor.led()).then(|| resting_move(living.actor.status, living.actor.asleep, chance()))??;
            Some((figure, play))
        };
        // Those that wait for the user share a third of the turns, so one asks now and then and ten do not jump at once.
        let (asking, others): (Vec<_>, Vec<_>) = all.into_iter().filter_map(ready).partition(|(_, play)| *play == Move::Ask);
        let mut pool = if chance() < 0.34 { asking } else { others };
        if !pool.is_empty() {
            let (figure, play) = pool.swap_remove((chance() * pool.len() as f64) as usize % pool.len());
            figure.update(cx, |living, cx| living.play(play, cx));
        }
        true
    }
}

/// Has the living figures of a bot make a move, as an answer to something the user did.
pub fn react(bot: &str, play: Move, cx: &mut App) {
    if look(cx).reduced_motion {
        return;
    }
    for figure in Troupe::living(cx) {
        // The pointer over a button lifts only a figure at rest.
        if figure.read(cx).bot == bot && (play != Move::Perk || figure.read(cx).actor.rests) {
            figure.update(cx, |living, cx| living.play(play, cx));
        }
    }
}

/// Every kind of eye as one closed line around its own middle: a stroke with round ends, whose width follows the
/// figure's squash as the web's does.
fn eye(kind: Eyes) -> Vec<(f64, f64)> {
    type P = (f64, f64);
    let (from, bend, to, line): (P, P, P, f64) = match kind {
        Eyes::Open => ((0., -1.35), (0., 0.), (0., 1.35), 2.5),
        Eyes::Joy => ((-1.7, 0.9), (0., -2.3), (1.7, 0.9), 1.5),
        Eyes::Shut => ((-1.7, -0.3), (0., 1.3), (1.7, -0.3), 1.4),
        Eyes::Sad => ((0., -0.5), (0., 0.), (0., 0.5), 2.4),
    };
    const ALONG: usize = 12;
    const END: usize = 10;
    let half = line / 2.;
    let on = |t: f64| {
        let mix = |a: f64, b: f64, c: f64| (1. - t) * (1. - t) * a + 2. * (1. - t) * t * b + t * t * c;
        let slope = |a: f64, b: f64, c: f64| 2. * (1. - t) * (b - a) + 2. * t * (c - b);
        let (dx, dy) = (slope(from.0, bend.0, to.0), slope(from.1, bend.1, to.1));
        ((mix(from.0, bend.0, to.0), mix(from.1, bend.1, to.1)), dy.atan2(dx))
    };
    let off = |((x, y), at): (P, f64), by: f64| (x + half * (at + by).cos(), y + half * (at + by).sin());
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut outline = Vec::with_capacity(2 * (ALONG + END));
    for back in [false, true] {
        let turned = if back { std::f64::consts::PI } else { 0. };
        for step in 0..=ALONG {
            let t = step as f64 / ALONG as f64;
            outline.push(off(on(if back { 1. - t } else { t }), turned - quarter));
        }
        for step in 1..END {
            outline.push(off(on(if back { 0. } else { 1. }), turned - quarter + step as f64 / END as f64 * 2. * quarter));
        }
    }
    outline
}

fn paint(frame: &Frame, color: Hsla, bounds: Bounds<Pixels>, window: &mut Window) {
    let scale = f64::from(bounds.size.width.as_f32()) / BOX;
    let place = |of: Affine| move |from: (f64, f64)| {
        let (x, y) = of.of(from);
        bounds.origin + point(px((x * scale) as f32), px((y * scale) as f32))
    };
    let body = frame.figure.then(frame.turn);
    for bar in frame.bars.iter().filter(|bar| bar.opacity > 0.) {
        let at = place(body);
        let (left, right, top, bottom, round) = (2.8, 21.2, bar.y, bar.y + 2.3, 0.4);
        let mut path = PathBuilder::fill();
        path.move_to(at((left + round, top)));
        for (corner, next) in [
            ((right, top), (right, top + round)),
            ((right, bottom), (right - round, bottom)),
            ((left, bottom), (left, bottom - round)),
            ((left, top), (left + round, top)),
        ] {
            let before = match corner {
                (x, y) if x == right && y == top => (right - round, top),
                (x, y) if x == right && y == bottom => (right, bottom - round),
                (x, _) if x == left && corner.1 == bottom => (left + round, bottom),
                _ => (left, top + round),
            };
            path.line_to(at(before));
            path.curve_to(at(next), at(corner));
        }
        path.close();
        fill(path, color.opacity(bar.opacity as f32), window);
    }
    let (edge, at) = (points(&frame.rays), place(body));
    let half = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
    let mut path = PathBuilder::fill();
    path.move_to(at(half(edge[edge.len() - 1], edge[0])));
    for (index, corner) in edge.iter().enumerate() {
        path.curve_to(at(half(*corner, edge[(index + 1) % edge.len()])), at(*corner));
    }
    path.close();
    fill(path, color, window);
    let outline = eye(frame.eyes);
    for side in frame.sides.iter().filter(|side| side.shown) {
        let at = place(frame.figure.then(side.place));
        let mut path = PathBuilder::fill();
        path.add_polygon(&outline.iter().map(|corner| at(*corner)).collect::<Vec<_>>(), true);
        fill(path, white(), window);
    }
}

fn fill(path: PathBuilder, color: Hsla, window: &mut Window) {
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}
