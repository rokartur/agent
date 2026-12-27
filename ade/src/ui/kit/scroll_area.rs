//! `@rokartur/ui/scroll-area`, and the scrollbars of every other area, which the web leaves to macOS.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{ScrollbarAxis, ScrollbarHandle, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Axis, Bounds, ElementId, FocusHandle, Hsla, KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollHandle,
    SharedString, StyleRefinement, Window, canvas, div, linear_color_stop, linear_gradient, point, px,
};

use super::motion::Glide;
use super::{focus_ring, focus_visible, motion, part};
use crate::look::{duration, fade, look, radius};

const FADE: f32 = 28.;

/// Whose scrollbars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The web kit's: there while the pointer is over the area.
    Kit,
    /// The overlay ones of macOS: there while the area scrolls.
    System,
}

struct Measures {
    /// Its distance from the area's edge, and from the ends.
    edge: f32,
    ends: f32,
    track: f32,
    /// The thumb's width and distance from the track's edge, and both once the pointer is over the track.
    thumb: (f32, f32),
    over: (f32, f32),
    shortest: f32,
    color: (f32, f32),
    lingers: Duration,
}

impl Kind {
    fn measures(self) -> Measures {
        match self {
            Kind::Kit => Measures {
                edge: 1.,
                ends: 3.,
                track: 11.,
                thumb: (5., 3.),
                over: (7., 2.),
                shortest: 28.,
                color: (0.3, 0.46),
                lingers: Duration::from_millis(900),
            },
            Kind::System => Measures {
                edge: 0.,
                ends: 2.,
                track: 14.,
                thumb: (8., 3.),
                over: (12., 1.),
                shortest: 18.,
                color: (0.5, 0.5),
                lingers: Duration::from_millis(500),
            },
        }
    }
}

struct Drag {
    axis: Axis,
    from: Point<Pixels>,
    offset: Point<Pixels>,
}

#[derive(Default)]
struct State {
    /// The pointer is over the area, and over the track of an axis.
    over: bool,
    over_track: Option<Axis>,
    drag: Option<Drag>,
    seen: Option<Point<Pixels>>,
    scrolled: Option<Instant>,
    asleep: Option<gpui_kit::Task<()>>,
    glide: Option<(Axis, Glide)>,
}

fn along<T: Copy>(axis: Axis, x: T, y: T) -> T {
    if axis == Axis::Vertical { y } else { x }
}

/// `offset` with the axis's part replaced, inside of what can scroll.
fn moved(handle: &dyn ScrollbarHandle, axis: Axis, to: Pixels) -> Point<Pixels> {
    let (offset, hidden) = (handle.offset(), hidden(handle, axis));
    let to = to.clamp(-hidden, px(0.));
    if axis == Axis::Vertical { point(offset.x, to) } else { point(to, offset.y) }
}

/// How much of the content is out of sight.
fn hidden(handle: &dyn ScrollbarHandle, axis: Axis) -> Pixels {
    let (whole, view) = (handle.content_size(), handle.viewport_bounds().size);
    along(axis, whole.width - view.width, whole.height - view.height).max(px(0.))
}

/// Where the thumb begins in a track of `length`, and how long it is.
fn thumb(length: f32, view: f32, whole: f32, scrolled: f32, shortest: f32) -> (f32, f32) {
    let size = (length * view / whole).max(shortest).min(length);
    ((length - size) * (scrolled / (whole - view)).clamp(0., 1.), size)
}

/// The scrollbars of an area that something else scrolls, such as a list: a child of the area's `relative` parent, over it.
#[derive(IntoElement)]
pub struct Scrollbars {
    id: ElementId,
    handle: Rc<dyn ScrollbarHandle>,
    axis: ScrollbarAxis,
    kind: Kind,
}

impl Scrollbars {
    pub fn new(id: impl Into<ElementId>, handle: &(impl ScrollbarHandle + Clone), axis: ScrollbarAxis, kind: Kind) -> Scrollbars {
        Scrollbars { id: id.into(), handle: Rc::new(handle.clone()), axis, kind }
    }
}

impl RenderOnce for Scrollbars {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Scrollbars { id, handle, axis, kind } = self;
        let state = window.use_keyed_state(part(&id, "bars"), cx, |_, _| State::default());
        let now = cx.background_executor().now();
        let measures = kind.measures();
        if let Some((axis, glide)) = state.read(cx).glide {
            let (at, there) = glide.at(now);
            handle.set_offset(moved(&*handle, axis, px(-at)));
            if there {
                state.update(cx, |state, _| state.glide = None);
            } else {
                window.request_animation_frame();
            }
        }
        let offset = handle.offset();
        if state.read(cx).seen != Some(offset) {
            state.update(cx, |state, cx| {
                // The first sight of it is no scroll.
                if state.seen.replace(offset).is_some() {
                    state.scrolled = Some(now);
                    let lingers = measures.lingers;
                    state.asleep = Some(cx.spawn(async move |state, cx| {
                        cx.background_executor().timer(lingers).await;
                        let _ = state.update(cx, |state: &mut State, cx| {
                            state.scrolled = None;
                            cx.notify();
                        });
                    }));
                }
            });
        }
        let (dragged, over_track, shown) = {
            let state = state.read(cx);
            let dragged = state.drag.as_ref().map(|drag| drag.axis);
            (dragged, state.over_track, state.scrolled.is_some() || dragged.is_some() || state.over && (kind == Kind::Kit || state.over_track.is_some()))
        };
        let lasts = if shown { duration::FAST } else { duration::CONSIDERED };
        let shown = transition(part(&id, "shown"), if shown { 1. } else { 0. }, Transition::new(lasts).easing(motion::easing(motion::STANDARD)), window, cx);

        let both = axis.is_both();
        let bounds = handle.viewport_bounds();
        let bars: Vec<_> = [Axis::Vertical, Axis::Horizontal]
            .into_iter()
            .filter(|of| if *of == Axis::Vertical { axis.has_vertical() } else { axis.has_horizontal() })
            .filter(|of| shown > 0. && hidden(&*handle, *of) > px(0.5))
            .map(|of| {
                let held = dragged == Some(of) || over_track == Some(of);
                let id = |vertical, horizontal| part(&id, along(of, horizontal, vertical));
                let grown = Transition::new(duration::FAST).easing(motion::easing(motion::STANDARD));
                let grown = transition(id("tall", "wide"), if held { 1. } else { 0. }, grown, window, cx);
                let between = |(from, to): (f32, f32)| from + (to - from) * grown;
                let (width, inset) = (between((measures.thumb.0, measures.over.0)), between((measures.thumb.1, measures.over.1)));
                let view = f32::from(along(of, bounds.size.width, bounds.size.height));
                let other = if both { measures.track + 2. } else { measures.ends };
                let length = view - measures.ends - other;
                let (start, size) = thumb(length, view, view + f32::from(hidden(&*handle, of)), -f32::from(along(of, offset.x, offset.y)), measures.shortest);
                let pill = div().absolute().rounded_full().bg(fade(look(cx).foreground, between(measures.color)));
                let track = div().id(id("track", "track across")).absolute().occlude().opacity(shown);
                let (track, pill) = if of == Axis::Vertical {
                    (
                        track.top(px(measures.ends)).right(px(measures.edge)).w(px(measures.track)).h(px(length)),
                        pill.top(px(start)).h(px(size)).right(px(inset)).w(px(width)),
                    )
                } else {
                    (
                        track.left(px(measures.ends)).bottom(px(measures.edge)).h(px(measures.track)).w(px(length)),
                        pill.left(px(start)).w(px(size)).bottom(px(inset)).h(px(width)),
                    )
                };
                let (hovered, pressed, handle) = (state.clone(), state.clone(), handle.clone());
                track
                    .on_hover(move |over, _, cx| {
                        hovered.update(cx, |state, cx| {
                            if *over {
                                state.over_track = Some(of);
                            } else if state.over_track == Some(of) {
                                state.over_track = None;
                            }
                            cx.notify();
                        })
                    })
                    .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                        cx.stop_propagation();
                        let origin = handle.viewport_bounds().origin;
                        let at = f32::from(along(of, event.position.x - origin.x, event.position.y - origin.y)) - measures.ends;
                        let now = cx.background_executor().now();
                        let still = look(cx).reduced_motion;
                        pressed.update(cx, |state, cx| {
                            if (start..start + size).contains(&at) {
                                handle.start_drag();
                                state.drag = Some(Drag { axis: of, from: event.position, offset: handle.offset() });
                            } else {
                                // A press beside the thumb pages toward it.
                                let from = -f32::from(along(of, handle.offset().x, handle.offset().y));
                                let to = from + view * if at < start { -0.9 } else { 0.9 };
                                let to = to.clamp(0., f32::from(hidden(&*handle, of)));
                                if still {
                                    handle.set_offset(moved(&*handle, of, px(-to)));
                                } else {
                                    state.glide = Some((of, Glide::new(from, to, now)));
                                }
                            }
                            cx.notify();
                        });
                    })
                    .child(pill)
            })
            .collect();

        let entered = state.clone();
        div()
            .id(id)
            .absolute()
            .inset_0()
            .on_hover(move |over, _, cx| {
                entered.update(cx, |state, cx| {
                    state.over = *over;
                    cx.notify();
                })
            })
            .children(bars)
            // The pointer may leave the thumb while it drags it.
            .when(dragged.is_some(), |root| {
                root.child(canvas(|_, _, _| (), move |_: Bounds<Pixels>, (), window, _| {
                    let (drag, drop) = (state.clone(), state.clone());
                    let (to, done) = (handle.clone(), handle.clone());
                    window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                        drag.update(cx, |state, cx| {
                            let Some(drag) = &state.drag else { return };
                            let view = f32::from(along(drag.axis, bounds.size.width, bounds.size.height));
                            let length = view - measures.ends - if both { measures.track + 2. } else { measures.ends };
                            let hidden = f32::from(hidden(&*to, drag.axis));
                            let (_, size) = thumb(length, view, view + hidden, 0., measures.shortest);
                            let travelled = along(drag.axis, event.position.x - drag.from.x, event.position.y - drag.from.y);
                            let start = along(drag.axis, drag.offset.x, drag.offset.y);
                            to.set_offset(moved(&*to, drag.axis, start - travelled * (hidden / (length - size).max(1.))));
                            cx.notify();
                        })
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                        done.end_drag();
                        drop.update(cx, |state, cx| {
                            state.drag = None;
                            cx.notify();
                        })
                    });
                }))
            })
    }
}

/// An area that scrolls, with its scrollbars, and with its content fading at the edges it goes past.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    axis: ScrollbarAxis,
    kind: Kind,
    name: Option<SharedString>,
    ground: Option<Hsla>,
    handle: Option<ScrollHandle>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ScrollArea {
    /// `ScrollArea` of the kit, which fades into `ground`, the color behind it.
    pub fn new(id: impl Into<ElementId>, axis: ScrollbarAxis, ground: Hsla) -> ScrollArea {
        ScrollArea { kind: Kind::Kit, ground: Some(ground), ..ScrollArea::plain(id, axis) }
    }

    /// `overflow: auto`, with the system's scrollbars and no fade.
    pub fn plain(id: impl Into<ElementId>, axis: ScrollbarAxis) -> ScrollArea {
        ScrollArea { id: id.into(), axis, kind: Kind::System, name: None, ground: None, handle: None, children: Vec::new(), style: StyleRefinement::default() }
    }

    /// What it holds, for a screen reader.
    pub fn name(mut self, name: impl Into<SharedString>) -> ScrollArea {
        self.name = Some(name.into());
        self
    }

    /// To scroll it from outside.
    pub fn track_scroll(mut self, handle: &ScrollHandle) -> ScrollArea {
        self.handle = Some(handle.clone());
        self
    }
}

impl Styled for ScrollArea {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for ScrollArea {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// Where a key scrolls to, from `at` of `most` in a view of `view` px, as in Chromium.
fn key_scroll(event: &KeyDownEvent, vertical: bool, at: f32, view: f32, most: f32) -> Option<f32> {
    let keys = &event.keystroke;
    if keys.modifiers.control || keys.modifiers.alt || keys.modifiers.platform {
        return None;
    }
    let page = (view * 0.875).max(view - 40.);
    let to = match keys.key.as_str() {
        "down" if vertical => at + 40.,
        "up" if vertical => at - 40.,
        "right" if !vertical => at + 40.,
        "left" if !vertical => at - 40.,
        "pagedown" if vertical => at + page,
        "pageup" if vertical => at - page,
        "space" if vertical => at + if keys.modifiers.shift { -page } else { page },
        "home" if vertical => 0.,
        "end" if vertical => most,
        _ => return None,
    };
    Some(to.clamp(0., most))
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ScrollArea { id, axis, kind, name, ground, handle, children, style } = self;
        let handle = handle.unwrap_or_else(|| window.use_keyed_state(part(&id, "scroll"), cx, |_, _| ScrollHandle::new()).read(cx).clone());
        let focus: FocusHandle = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
        let (offset, most) = (handle.offset(), handle.max_offset());
        let fades = ground.map(|ground| {
            let clear = Hsla { a: 0., ..ground };
            let edge = |hidden: Pixels, angle: f32| {
                let deep = hidden.min(px(FADE));
                let band = div().absolute().bg(linear_gradient(angle, linear_color_stop(ground, 0.), linear_color_stop(clear, 1.)));
                (deep > px(0.)).then(|| if angle % 180. == 0. { band.left_0().right_0().h(deep) } else { band.top_0().bottom_0().w(deep) })
            };
            let (vertical, horizontal) = (axis.has_vertical(), axis.has_horizontal());
            [
                edge(-offset.y, 180.).filter(|_| vertical).map(|band| band.top_0()),
                edge(most.y + offset.y, 0.).filter(|_| vertical).map(|band| band.bottom_0()),
                edge(-offset.x, 90.).filter(|_| horizontal).map(|band| band.left_0()),
                edge(most.x + offset.x, 270.).filter(|_| horizontal).map(|band| band.right_0()),
            ]
        });
        let bars = Scrollbars::new(part(&id, "scrollbars"), &handle, axis, kind);
        let state = window.use_keyed_state(part(&part(&id, "scrollbars"), "bars"), cx, |_, _| State::default());
        let (focused, scrolled) = (focus.clone(), handle.clone());
        let mut root = div().relative().flex().flex_col().min_w_0().min_h_0().overflow_hidden();
        root.style().refine(&style);
        root.child(
            div()
                .id(id)
                .track_focus(&focus.tab_stop(true))
                .when_some(name, |area, name| area.role(Role::Region).aria_label(name))
                .flex_1()
                .min_w_0()
                .min_h_0()
                .track_scroll(&handle)
                .when(axis.has_vertical(), |area| area.overflow_y_scroll())
                .when(axis.has_horizontal(), |area| area.overflow_x_scroll())
                .on_key_down(move |event, window, cx| {
                    // Keys of what is in it are its own.
                    if !focused.is_focused(window) {
                        return;
                    }
                    let (offset, most, view) = (scrolled.offset(), scrolled.max_offset(), scrolled.bounds().size);
                    let to = [Axis::Vertical, Axis::Horizontal].into_iter().find_map(|of| {
                        let vertical = of == Axis::Vertical;
                        let at = -f32::from(along(of, offset.x, offset.y));
                        let to = key_scroll(event, vertical, at, along(of, view.width, view.height).into(), along(of, most.x, most.y).into())?;
                        Some((of, at, to))
                    });
                    let Some((of, at, to)) = to else { return };
                    cx.stop_propagation();
                    window.prevent_default();
                    let now = cx.background_executor().now();
                    if look(cx).reduced_motion {
                        scrolled.set_offset(moved(&scrolled, of, px(-to)));
                        window.refresh();
                    } else {
                        state.update(cx, |state, cx| {
                            state.glide = Some((of, Glide::new(at, to, now)));
                            cx.notify();
                        });
                    }
                })
                .children(children),
        )
        .children(fades.into_iter().flatten().flatten())
        .child(bars)
        .children(ring)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbs() {
        assert_eq!(thumb(94., 100., 400., 0., 28.), (0., 28.));
        assert_eq!(thumb(94., 100., 200., 50., 28.), (23.5, 47.));
        assert_eq!(thumb(94., 100., 200., 100., 28.), (47., 47.));
        // Bounced past its end it stays in the track.
        assert_eq!(thumb(94., 100., 200., 120., 28.), (47., 47.));
    }
}
