//! The faces of the bots' panel (`bots-faces.tsx`): a bot's mark, its card under a resting pointer, and what is dragged
//! to or from a bot. The panel around them and its keys are `panel.rs`'s.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_core::bots::{Bot, BotState};
use ade_host::bots::View;
use gpui_kit::base::{Align, ElementExt as _, Placement, Positioner, TOP_PRIORITY, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Canvas, Context, Div, ElementId, Entity, FocusHandle, Global, Hsla, PathBuilder, Pixels, Role, SharedString, Stateful, Subscription, Task, WeakEntity, Window,
    canvas, deferred, div, point, rgb, white,
};

use super::figure::Figure;
use super::figures::tint;
use super::model::{BotStatus, LineTone, age, belongings, last_active, line_of, status_of, talk_status, talks_of};
use super::parts::{now, open_session, pressable};
use crate::look::color::parse;
use crate::look::page::{px, text};
use crate::look::{duration, fade, floating, look, radius};
use crate::ui::icons::icon;
use crate::ui::kit::{motion, overlay, part, tabular};

/// The colors of the sidebar the bots stand in (`--sb-*`, `--bots-*`).
#[derive(Clone, Copy)]
pub struct Tones {
    pub hover: Hsla,
    pub active: Hsla,
    /// Around the open row.
    pub edge: Hsla,
    pub label: Hsla,
    /// The keyboard's focus.
    pub ring: Hsla,
    pub blue: Hsla,
    pub green: Hsla,
    pub amber: Hsla,
    pub red: Hsla,
}

pub fn tones(cx: &App) -> Tones {
    let look = look(cx);
    let css = |text: &str| crate::look::color::hsla(parse(text, &|_| None).unwrap_or_default());
    let ring = look.system_accent;
    if look.dark {
        let over = |share| fade(look.foreground, share);
        Tones {
            hover: over(0.08),
            active: over(0.11),
            edge: gpui_kit::transparent_black(),
            label: css("#8f8f8f"),
            ring,
            blue: css("#5b9bff"),
            green: css("#5fc795"),
            amber: css("#e2b04a"),
            red: css("#f2827a"),
        }
    } else {
        Tones {
            hover: css("oklch(99.2% 0 0)"),
            active: white(),
            edge: fade(look.border, 0.7),
            label: look.text_muted,
            ring,
            blue: css("#2f6fe0"),
            green: css("#23744d"),
            amber: css("#8a5a00"),
            red: css("#b3332c"),
        }
    }
}

/// `box-shadow: inset 0 0 0 {width}px {color}`.
pub fn inset(color: Hsla, width: f32) -> Vec<BoxShadow> {
    vec![BoxShadow { color, offset: Default::default(), blur_radius: px(0.), spread_radius: px(width), inset: true }]
}

/// `box-shadow: 0 0 0 {width}px {color}`.
pub fn outset(color: Hsla, width: f32) -> Vec<BoxShadow> {
    vec![BoxShadow { color, offset: Default::default(), blur_radius: px(0.), spread_radius: px(width), inset: false }]
}

/// `.bots-time`.
pub fn time(words: impl Into<SharedString>, cx: &App) -> Div {
    div().data("class", "bots-time").flex_none().text_size(px(12.)).font_features(tabular()).text_color(tones(cx).label).child(words.into())
}

/// Where a mark stands, which decides its size.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    /// At the corner of a face.
    Face,
    /// At the corner of a row's small figure, where work is a dot too.
    Row,
    /// In a line, with room for the bubble.
    Line,
    /// In a heading, a dot alone.
    Heading,
}

/// What a bot or a conversation is at, as a dot; work is a bubble with three dots that type. None for one at rest.
pub fn mark(id: impl Into<ElementId>, status: BotStatus, beside: Beside, silent: bool, window: &mut Window, cx: &mut App) -> Option<Stateful<Div>> {
    let color = match status {
        BotStatus::Idle | BotStatus::Paused => return None,
        BotStatus::Working => rgb(0x2f9e6a).into(),
        BotStatus::Asks => rgb(0xd9961f).into(),
        BotStatus::Failed => rgb(0xd8453d).into(),
        BotStatus::Unread => tones(cx).blue,
    };
    let id = id.into();
    let types = status == BotStatus::Working && matches!(beside, Beside::Face | Beside::Line);
    let side = if beside == Beside::Face { 10. } else { 8. };
    let (width, height, round) = if types { (20., 12., 6.) } else { (side, side, side / 2.) };
    let mut mark = div().id(id.clone()).flex_none().w(px(width)).h(px(height)).rounded(px(round)).bg(color);
    // A ring of the panel's own color sets it off the figure.
    let surface = look(cx).surface;
    match beside {
        Beside::Face => mark = mark.absolute().right(px(if types { -9. } else { -5. })).bottom(px(-2.)).shadow(outset(surface, 2.)),
        Beside::Row => mark = mark.absolute().right(px(-3.)).bottom_0().shadow(outset(surface, 1.5)),
        Beside::Line | Beside::Heading => {}
    }
    if !silent {
        mark = mark.role(Role::Image).aria_label(status.label());
    }
    Some(mark.when(types, |mark| {
        // Held in a shell, so that a frame of the dots draws the dots and not the whole sidebar.
        struct Held(Entity<Typing>);
        let held = window.use_keyed_state(part(&id, "typing"), cx, |_, cx| Held(cx.new(|cx| Typing { since: cx.background_executor().now(), seen: true, frame: None })));
        mark.child(held.read(cx).0.clone())
    }))
}

/// The three dots of a bubble (`bots-type`).
struct Typing {
    since: Instant,
    seen: bool,
    frame: Option<Task<()>>,
}

impl Render for Typing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let still = look(cx).reduced_motion;
        let at = cx.background_executor().now().saturating_duration_since(self.since).as_secs_f32();
        self.frame = (!still && self.seen).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
        });
        let this = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, (), window, cx| {
                let seen = window.content_mask().bounds.intersects(&bounds);
                let _ = this.update(cx, |typing, cx| {
                    if !std::mem::replace(&mut typing.seen, seen) && seen {
                        cx.notify();
                    }
                });
                for dot in 0..3 {
                    let up = if still { None } else { Some(lift(at - 0.15 * dot as f32)) };
                    let (opacity, rise) = up.map_or((1., 0.), |up| (0.45 + 0.55 * up, 1.5 * up));
                    let place = bounds.origin + point(px(3.5 + 5. * dot as f32), px(4.5 - rise));
                    let dot = Bounds::new(place, gpui_kit::size(px(3.), px(3.)));
                    window.paint_quad(gpui_kit::fill(dot, white().opacity(opacity)).corner_radii(px(1.5)));
                }
            },
        )
        .w(px(20.))
        .h(px(12.))
    }
}

/// How far up a dot is, 0 to 1, `at` seconds into its animation: up at 30 % of 1.2 seconds, down from 60 % on, each way
/// with `ease`.
fn lift(at: f32) -> f32 {
    if at < 0. {
        return 0.;
    }
    let ease = |share: f32| motion::easing(motion::EASE).sample(share);
    match (at / 1.2).fract() {
        way if way < 0.3 => ease(way / 0.3),
        way if way < 0.6 => 1. - ease((way - 0.3) / 0.3),
        _ => 0.,
    }
}

/// A bot's figure, which moves by its status, with a mark for it. `grown` is one a thread is held over.
pub fn marked(id: impl Into<ElementId>, bot: &Bot, size: f32, status: BotStatus, beside: Beside, grown: bool, window: &mut Window, cx: &mut App) -> Div {
    let id = id.into();
    let to = if grown { 1.14 } else { 1. };
    let grows = Transition::new(Duration::from_millis(180)).easing(motion::easing([0.3, 1.6, 0.6, 1.]));
    let scale = transition(part(&id, "grown"), to, grows, window, cx);
    let figure = Figure::new(bot.avatar, size * scale).lives(part(&id, "figure"), bot.id.clone(), status, bot.state == BotState::Paused);
    let over = px(size * (1. - scale) / 2.);
    div().relative().flex_none().size(px(size)).child(div().absolute().left(over).top(over).child(figure)).children(mark(part(&id, "mark"), status, beside, false, window, cx))
}

/// A bot at work glows in its color, which comes and goes with its work.
pub fn glow(id: impl Into<ElementId>, color: Hsla, on: bool, window: &mut Window, cx: &mut App) -> Option<impl IntoElement> {
    let shown = transition(id.into(), if on { 0.8 } else { 0. }, Transition::new(Duration::from_millis(400)).easing(motion::easing(motion::EASE)), window, cx);
    (shown > 0.).then(|| radial(color.opacity(0.42 * shown)).absolute().top(px(-6.)).bottom(px(8.)).left_0().right_0())
}

/// `radial-gradient(closest-side, color, transparent)`.
pub fn radial(color: Hsla) -> Canvas<()> {
    const RINGS: usize = 24;
    // Nested, each adds its share, so the color falls evenly from the middle to the edge.
    let layer = 1. - (1. - color.a).powf(1. / RINGS as f32);
    let color = Hsla { a: 1., ..color };
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let (middle, wide, high) = (bounds.center(), bounds.size.width / 2., bounds.size.height / 2.);
            for ring in 1..=RINGS {
                let share = ring as f32 / RINGS as f32;
                let at = |x: f32, y: f32| middle + point(wide * share * x, high * share * y);
                // A quarter of an ellipse as one cubic curve.
                const BEND: f32 = 0.5523;
                let mut path = PathBuilder::fill();
                path.move_to(at(1., 0.));
                path.cubic_bezier_to(at(0., 1.), at(1., BEND), at(BEND, 1.));
                path.cubic_bezier_to(at(-1., 0.), at(-BEND, 1.), at(-1., BEND));
                path.cubic_bezier_to(at(0., -1.), at(-1., -BEND), at(-BEND, -1.));
                path.cubic_bezier_to(at(1., 0.), at(BEND, -1.), at(1., -BEND));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color.opacity(layer));
                }
            }
        },
    )
}

// ---- The card beside a bot ------------------------------------------------------------------------------------------

/// The pointer rests this long before a card opens.
const REST: Duration = Duration::from_millis(350);
/// It may cross to the card in this time.
const LEAVE: Duration = Duration::from_millis(300);
/// For this long after one closed the next opens almost at once.
const WARM: Duration = Duration::from_millis(300);
/// Even then it waits this long, so that crossing a bot on the way to an open card does not take the card.
const MEANT: Duration = Duration::from_millis(100);
/// How far a card comes.
const TRAVEL: f32 = 4.;
/// How many conversations a card names.
const NAMED: usize = 3;

/// The card that is open, and when the last one closed.
#[derive(Default)]
struct Cards {
    open: Option<WeakEntity<Resting>>,
    closed: Option<Instant>,
}

impl Global for Cards {}

/// Whether the pointer rests on a bot, and its card.
#[derive(Default)]
struct Resting {
    bounds: Bounds<Pixels>,
    over: bool,
    over_card: bool,
    focused: bool,
    /// What had the window's focus when it was drawn last.
    elsewhere: Option<FocusHandle>,
    open: bool,
    /// Closed by Escape: it does not open again before the pointer came anew.
    dismissed: bool,
    /// Another one was there, so this one only fades.
    instant: bool,
    turned: Option<Instant>,
    waiting: Option<Task<()>>,
    escape: Option<Subscription>,
}

impl Resting {
    fn show(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        if self.open {
            return;
        }
        let (now, me) = (cx.background_executor().now(), cx.weak_entity());
        let last = std::mem::replace(cx.default_global::<Cards>(), Cards { open: Some(me), closed: None });
        let other = last.open.and_then(|other| other.upgrade()).filter(|other| other.entity_id() != cx.entity_id());
        self.instant = other.is_some() || last.closed.is_some_and(|at| now.saturating_duration_since(at) < WARM);
        if let Some(other) = other {
            other.update(cx, |other, cx| {
                (other.open, other.turned, other.escape) = (false, Some(now), None);
                cx.notify();
            });
        }
        (self.open, self.turned) = (true, Some(now));
        self.escape = Some(cx.observe_keystrokes(|resting, event, _, cx| {
            if event.keystroke.key == "escape" {
                resting.dismissed = true;
                resting.hide(cx);
            }
        }));
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        (self.waiting, self.escape) = (None, None);
        if self.open {
            let now = Some(cx.background_executor().now());
            *cx.default_global::<Cards>() = Cards { open: None, closed: now };
            (self.open, self.turned) = (false, now);
            cx.notify();
        }
    }

    /// Opens or closes it a while after the pointer or the focus came or left.
    fn moved(&mut self, cx: &mut Context<Self>) {
        let held = self.over || self.over_card || self.focused;
        self.waiting = None;
        if held == self.open || held && self.dismissed {
            return;
        }
        let now = cx.background_executor().now();
        let cards = cx.default_global::<Cards>();
        let warm = cards.open.as_ref().is_some_and(|open| open.upgrade().is_some()) || cards.closed.is_some_and(|at| now.saturating_duration_since(at) < WARM);
        let wait = match (held, warm) {
            (false, _) => LEAVE,
            (true, true) => MEANT,
            (true, false) => REST,
        };
        self.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |resting, cx| if held { resting.show(cx) } else { resting.hide(cx) });
        }));
    }
}

/// `child` with the bot's card beside it while the pointer rests on it, or the keyboard is on it (`focused`). `own` are
/// the controls of `child`: the focus that lands anywhere else, such as in a page that opens, closes the card at once.
pub fn with_card(id: impl Into<ElementId>, bot: &str, view: &Rc<View>, focused: bool, own: &[&FocusHandle], child: impl IntoElement, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id = id.into();
    let state = window.use_keyed_state(part(&id, "card"), cx, |_, _| Resting::default());
    // A menu that opens at the pointer would be covered, and what is dragged has the pointer to itself.
    let covered = overlay::any_open(window, cx) || cx.has_active_drag();
    if covered && (state.read(cx).open || state.read(cx).waiting.is_some()) {
        state.update(cx, |resting, cx| resting.hide(cx));
    }
    if focused != state.read(cx).focused {
        state.update(cx, |resting, cx| {
            resting.focused = focused;
            if focused {
                resting.dismissed = false;
                resting.show(cx);
            } else {
                resting.moved(cx);
            }
        });
    }
    let now = window.focused(cx);
    if state.read(cx).elsewhere != now {
        let left = now.as_ref().is_some_and(|now| !own.contains(&now));
        state.update(cx, |resting, cx| {
            resting.elsewhere = now;
            if left && resting.open && !resting.over_card {
                resting.hide(cx);
            }
        });
    }
    let time = cx.background_executor().now();
    let (opacity, away, moving) = pose(state.read(cx), look(cx).reduced_motion, time);
    if moving {
        window.request_animation_frame();
    }
    let card = (opacity > 0. && !covered).then(|| view.bots.iter().find(|one| one.id == bot)).flatten().map(|bot| {
        let (over, pressed, side) = (state.clone(), state.clone(), Rc::new(Cell::new(Placement::Right)));
        let look = look(cx);
        let surface = text(crate::ui::popup(cx), 400, 13., 18.)
            .id("bots-peek")
            .role(Role::Tooltip)
            .w(px(296.))
            .p(px(12.))
            .rounded(radius::PANEL)
            .border_1()
            .border_color(look.border)
            .bg(look.surface_raised)
            .shadow(floating())
            .occlude()
            .relative()
            .left(px(-away))
            .opacity(opacity)
            .on_hover(move |is, _, cx| {
                over.update(cx, |resting, cx| {
                    resting.over_card = *is;
                    resting.moved(cx);
                })
            })
            .on_mouse_down_out(move |_, _, cx| {
                pressed.update(cx, |resting, cx| {
                    if !resting.over {
                        resting.hide(cx);
                    }
                })
            })
            .child(card(bot, view, window, cx));
        let placed = side.clone();
        deferred(
            Positioner::side(state.read(cx).bounds)
                .placement(side.get())
                .align(Align::Start)
                .offset(px(8.))
                .margin(px(12.))
                .on_position(move |to| placed.set(to.placement.unwrap_or(Placement::Right)))
                .child(surface),
        )
        .with_priority(TOP_PRIORITY)
    });
    let (over, clicked, measured) = (state.clone(), state.clone(), state);
    div()
        .id(id)
        .on_hover(move |is, _, cx| {
            over.update(cx, |resting, cx| {
                resting.over = *is;
                resting.dismissed &= *is;
                resting.moved(cx);
            })
        })
        // A click ends the wait, so no card comes over what the click or a key opened meanwhile.
        .on_click(move |_, _, cx| {
            clicked.update(cx, |resting, cx| {
                resting.dismissed = false;
                resting.show(cx);
            })
        })
        .on_prepaint(move |bounds, _, cx| measured.update(cx, |resting, _| resting.bounds = bounds))
        .child(child)
        .children(card)
}

/// How visible the card is, how far from its place, and whether it still moves.
fn pose(state: &Resting, reduced: bool, now: Instant) -> (f32, f32, bool) {
    let Some(turned) = state.turned else { return (0., 0., false) };
    let passed = now.saturating_duration_since(turned);
    let still = reduced || state.instant;
    if !state.open {
        let gone = motion::along(passed, duration::INSTANT, motion::STANDARD);
        return (1. - gone, 0., gone < 1.);
    }
    let fades = if still { Duration::from_millis(63) } else { duration::FAST };
    let (opacity, come) = (motion::along(passed, fades, motion::ENTER), (passed.as_secs_f32() / duration::CONSIDERED.as_secs_f32()).min(1.));
    let away = if still { 0. } else { TRAVEL * (1. - motion::spring_curve().sample(come)) };
    (opacity.max(0.01), away, opacity < 1. || !still && come < 1.)
}

fn card(bot: &Bot, view: &View, window: &mut Window, cx: &mut App) -> AnyElement {
    let of = belongings(view, &bot.id);
    let of = Some(&of);
    let status = status_of(bot, of);
    // What it works on is among the conversations below, so while it works the card has its last words.
    let line = line_of(bot, of, if status == BotStatus::Working { BotStatus::Idle } else { status });
    let talks = talks_of(of);
    let secondary = look(cx).text_secondary;
    let small = |words: &str| div().truncate().text_size(px(12.)).text_color(secondary).child(SharedString::from(words.to_string()));
    let role = if !bot.role.is_empty() {
        &bot.role
    } else if bot.captain {
        "Captain"
    } else {
        "Bot"
    };
    let header = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(Figure::new(bot.avatar, 40.).lives("peek-figure", bot.id.clone(), status, bot.state == BotState::Paused))
        .child(div().flex().flex_col().min_w_0().flex_1().child(text(div(), 600, 14., 18.).truncate().child(SharedString::from(bot.name.clone()))).child(small(role)))
        .child(time(age(last_active(of), now()), cx).self_start().text_color(secondary));
    let said = (line.text != bot.role).then(|| {
        div()
            .flex()
            .gap(px(8.))
            .child(div().flex_none().mt(px(2.)).text_color(secondary).child(icon("message-circle", 14.)))
            .child(div().min_w_0().flex_1().line_clamp(3).child(SharedString::from(line.text)))
    });
    let named = (!talks.is_empty()).then(|| {
        let muted = look(cx).surface_muted;
        let rows: Vec<AnyElement> = talks
            .iter()
            .take(NAMED)
            .map(|session| {
                let id = SharedString::from(format!("peek-{}", session.id));
                let to = session.id.clone();
                pressable(id.clone(), session.title.clone(), radius::MD, window, cx)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(radius::MD)
                    .hover(move |row| row.bg(muted))
                    .on_click(move |_, window, cx| open_session(&to, window, cx))
                    .child(div().min_w_0().flex_1().truncate().child(SharedString::from(session.title.clone())))
                    .children(mark(format!("{id}-mark"), talk_status(session), Beside::Line, false, window, cx))
                    .into_any_element()
            })
            .collect();
        let more = talks.len().saturating_sub(NAMED);
        let border = look(cx).border;
        div()
            .flex()
            .flex_col()
            .mx(px(-6.))
            .mb(px(-4.))
            .pt(px(6.))
            .border_t_1()
            .border_color(border)
            .children(rows)
            .when(more > 0, |talks| talks.child(small(&format!("{more} more")).px(px(6.)).py(px(2.))))
    });
    div().flex().flex_col().gap(px(10.)).child(header).children(said).children(named).into_any_element()
}

/// The color of what a row says.
pub fn line_color(tone: LineTone, cx: &App) -> Hsla {
    let tones = tones(cx);
    match tone {
        LineTone::Asks => tones.amber,
        LineTone::Working => tones.green,
        LineTone::Failed => tones.red,
        _ => look(cx).text_secondary,
    }
}

// ---- Drags ----------------------------------------------------------------------------------------------------------

/// A bot on its way to a group or a project.
#[derive(Clone)]
pub struct Moved(pub Bot);

/// What follows the pointer while a bot is dragged.
pub struct Ghost(pub Bot);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(cx);
        text(crate::ui::popup(cx), 500, 13., 18.)
            .flex()
            .items_center()
            .gap(px(8.))
            .max_w(px(260.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(look.border)
            .bg(look.surface_raised)
            .opacity(0.9)
            .child(Figure::new(self.0.avatar, 22.))
            .child(div().truncate().child(SharedString::from(self.0.name.clone())))
    }
}

/// Where what is dragged over the sidebar would land: a bot by its id, a group as `group:<name>`, a project as
/// `project:<folder>`; with the part of the window that says so.
#[derive(Default)]
struct Target(Option<(String, Bounds<Pixels>)>);

impl Global for Target {}

/// What a drag in the sidebar would land on now.
pub fn target(cx: &App) -> Option<&str> {
    cx.has_active_drag().then(|| aimed(cx)).flatten()
}

/// The same for what hangs under the pointer: while it is drawn the engine knows of no drag.
pub fn aimed(cx: &App) -> Option<&str> {
    cx.try_global::<Target>()?.0.as_ref().map(|(key, _)| key.as_str())
}

/// Hears that the pointer of a drag is over the element at `bounds`, which stands for `key` when it would take the drag.
pub fn aim(key: Option<&str>, bounds: Bounds<Pixels>, inside: bool, cx: &mut App) {
    let target = &mut cx.default_global::<Target>().0;
    let next = match (key, inside) {
        (Some(key), true) => Some((key.to_string(), bounds)),
        // Only the part that said so takes it back: a group has many.
        _ if target.as_ref().is_some_and(|(_, by)| *by == bounds) => None,
        _ => return,
    };
    if *target != next {
        *target = next;
        cx.refresh_windows();
    }
}

/// The bot's color for what lights up or is ringed in it.
pub fn color_of(bot: &Bot) -> Hsla {
    tint(bot.avatar)
}
