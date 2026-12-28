//! Two fingers sideways on the trackpad go back and forward through the threads (`history-swipe.tsx`).

use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, Context, DispatchPhase, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, TouchPhase, Window, canvas, div, point, px};

use super::Workspace;
use crate::look::{look, page_px};
use crate::ui::icons::icon;
use crate::ui::kit::{dialog, motion};

/// How far the fingers go before letting go of them goes back.
const THRESHOLD: f32 = 120.;
/// The width of the sign at the edge.
const SIGN: f32 = 56.;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Phase {
    #[default]
    Idle,
    Pending,
    Tracking,
    Ignored,
}

#[derive(Default)]
pub struct Swipe {
    phase: Phase,
    /// Where the fingers went since the gesture began, and all the way they made.
    x: f32,
    y: f32,
    way: (f32, f32),
    back: bool,
    distance: f32,
    from: Point<Pixels>,
    /// What lies under the pointer took the event for its own scrolling.
    taken: bool,
    /// How far up or down the event that went on level went.
    strayed: f32,
    /// The swipe followed the event before the panes got it.
    heard: bool,
    /// The sign goes away from here.
    leaving: Option<(bool, f32, Point<Pixels>, usize)>,
    count: usize,
}

impl Swipe {
    pub fn reset(&mut self) {
        self.ignore();
        self.phase = Phase::Idle;
    }

    fn ignore(&mut self) {
        if self.phase == Phase::Tracking {
            self.count += 1;
            self.leaving = Some((self.back, self.distance, self.from, self.count));
        }
        self.phase = Phase::Ignored;
    }

    /// Follows one event; `can` says whether there is a thread to go to. True when the fingers let go far enough.
    fn follow(&mut self, dx: f32, dy: f32, phase: TouchPhase, at: Point<Pixels>, can: impl Fn(bool) -> bool) -> bool {
        match phase {
            TouchPhase::Started => {
                self.reset();
                (self.phase, self.x, self.y, self.way, self.from, self.leaving) = (Phase::Pending, 0., 0., (0., 0.), at, None);
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let go = phase == TouchPhase::Ended && self.phase == Phase::Tracking && self.distance >= THRESHOLD;
                self.ignore();
                return go;
            }
            TouchPhase::Moved => {}
        }
        match self.phase {
            Phase::Pending => {
                self.x += dx;
                self.y += dy;
                self.way = (self.x.abs(), self.y.abs());
                if self.way.0 + self.way.1 < 8. {
                    return false;
                }
                self.back = self.x > 0.;
                if self.way.0 <= self.way.1 || !can(self.back) {
                    self.ignore();
                    return false;
                }
                (self.phase, self.distance) = (Phase::Tracking, self.way.0);
            }
            Phase::Tracking => {
                self.way = (self.way.0 + dx.abs(), self.way.1 + dy.abs());
                self.distance = (self.distance + if self.back { dx } else { -dx }).max(0.);
            }
            Phase::Idle | Phase::Ignored => return false,
        }
        if self.way.0 + self.way.1 >= 30. && self.way.0 <= 2. * self.way.1 {
            self.ignore();
        }
        false
    }
}

impl Workspace {
    /// Hears the wheel under everything else of the window, so that it knows what a pane left of it.
    pub fn swipe_listener(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let listen = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    let _ = this.update(cx, |workspace, cx| match phase {
                        DispatchPhase::Capture => {
                            if std::mem::replace(&mut workspace.swipe.taken, true) && event.touch_phase == TouchPhase::Moved && workspace.swipe.phase == Phase::Pending {
                                workspace.swipe.ignore();
                            }
                            workspace.straighten(event, window, cx);
                        }
                        DispatchPhase::Bubble => {
                            workspace.swipe.taken = false;
                            if !workspace.swipe.heard {
                                workspace.swiped(event, window, cx);
                            }
                        }
                    });
                });
            },
        );
        listen.absolute().size_0()
    }

    /// Fingers never move quite level, and every pane that scrolls up and down would take what they stray. So, as the system
    /// does, an event that goes more sideways than up or down goes on level: only what scrolls sideways takes it then. What a
    /// steeper one scrolls says nothing about the swipe, which follows it at once.
    fn straighten(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.swipe.heard = false;
        let ScrollDelta::Pixels(delta) = event.delta else { return };
        let open = matches!(self.swipe.phase, Phase::Pending | Phase::Tracking);
        let undecided = event.touch_phase == TouchPhase::Started || event.touch_phase == TouchPhase::Moved && open;
        if !undecided || delta.y == px(0.) || event.modifiers.control || event.modifiers.shift {
            return;
        }
        self.swipe.taken = false;
        if delta.x.abs() <= delta.y.abs() {
            self.swipe.heard = true;
            return self.swiped(event, window, cx);
        }
        self.swipe.strayed = f32::from(delta.y);
        let level = ScrollEvent { delta: ScrollDelta::Pixels(point(delta.x, px(0.))), ..event.clone() };
        cx.stop_propagation();
        window.defer(cx, move |window, cx| {
            window.dispatch_event(PlatformInput::Scroll(level), cx);
        });
    }

    fn swiped(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ScrollDelta::Pixels(delta) = event.delta else { return };
        if event.modifiers.control || event.modifiers.shift || dialog::any_open(window, cx) {
            return self.swipe.ignore();
        }
        let was = (self.swipe.phase, self.swipe.distance);
        let (visits, list) = (self.visits.clone(), self.list.clone());
        let dy = f32::from(delta.y) + std::mem::take(&mut self.swipe.strayed);
        let go = self.swipe.follow(f32::from(delta.x), dy, event.touch_phase, event.position, |back| visits.can_step(if back { -1 } else { 1 }, &list));
        if go {
            self.step_history(if self.swipe.back { -1 } else { 1 }, window, cx);
        }
        if was != (self.swipe.phase, self.swipe.distance) && (was.0 == Phase::Tracking || self.swipe.phase == Phase::Tracking) {
            cx.notify();
        }
    }

    /// The arrow that comes in from the edge while the fingers move.
    pub fn swipe_view(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (back, distance, from, leaving) = match (self.swipe.phase, self.swipe.leaving) {
            (Phase::Tracking, _) => (self.swipe.back, self.swipe.distance, self.swipe.from, None),
            (_, Some((back, distance, from, count))) => (back, distance, from, Some(count)),
            _ => return None,
        };
        let look = look(cx);
        let (ground, color) = if look.dark { (gpui_kit::black(), gpui_kit::white()) } else { (look.text_muted, look.foreground) };
        let progress = (distance / THRESHOLD).min(1.);
        let place = move |progress: f32| px(-SIGN * (1. - progress * 0.5));
        let top = (from.y - px(28.)).max(px(0.)).min(window.viewport_size().height - px(SIGN));
        let sign = div()
            .data("history-swipe", if back { "back" } else { "forward" })
            .data("armed", progress == 1. && leaving.is_none())
            .absolute()
            .top(top)
            .flex()
            .items_center()
            .size(px(SIGN))
            .rounded_full()
            .bg(ground)
            .text_color(color)
            .map(|sign| if back { sign.left(place(progress)).justify_end().pr(px(8.)) } else { sign.right(place(progress)).pl(px(8.)) })
            .child(icon(if back { "arrow-left" } else { "arrow-right" }, 16.).when(progress < 1. || leaving.is_some(), |icon| icon.opacity(0.4)));
        let sign = match leaving {
            None => sign.into_any_element(),
            Some(count) => sign
                .with_animation(
                    ("swipe-out", count as u64),
                    Animation::new(Duration::from_millis(200)).with_easing(|at| motion::along(Duration::from_secs_f32(at), Duration::from_secs(1), [0., 0., 0.2, 1.])),
                    move |sign, gone| {
                        let at = place(progress * (1. - gone));
                        let sign = sign.opacity(1. - gone);
                        if back { sign.left(at) } else { sign.right(at) }
                    },
                )
                .into_any_element(),
        };
        Some(div().absolute().top_0().bottom_0().right_0().left(page_px(self.beside(window, cx), cx)).overflow_hidden().child(sign))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(events: &[(f32, f32, TouchPhase)], can: bool) -> (bool, Phase) {
        let mut swipe = Swipe::default();
        let went = events.iter().fold(false, |went, (dx, dy, phase)| went | swipe.follow(*dx, *dy, *phase, Point::default(), |_| can));
        (went, swipe.phase)
    }

    #[test]
    fn only_a_long_sideways_swipe_with_somewhere_to_go_goes() {
        use TouchPhase::{Ended, Moved, Started};
        assert_eq!(run(&[(4., 0., Started), (60., 2., Moved), (70., 1., Moved), (0., 0., Ended)], true), (true, Phase::Ignored));
        assert!(!run(&[(4., 0., Started), (60., 2., Moved), (0., 0., Ended)], true).0);
        assert!(!run(&[(4., 0., Started), (60., 2., Moved), (70., 1., Moved), (0., 0., Ended)], false).0);
        assert!(!run(&[(0., 4., Started), (60., 80., Moved), (200., 0., Moved), (0., 0., Ended)], true).0);
        // Back again before letting go.
        assert!(!run(&[(4., 0., Started), (130., 0., Moved), (-60., 0., Moved), (0., 0., Ended)], true).0);
        // What the fingers left rolling does not count.
        assert_eq!(run(&[(9., 0., Started), (0., 0., Ended), (200., 0., Moved)], true), (false, Phase::Ignored));
    }
}
