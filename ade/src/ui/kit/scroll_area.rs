//! `@rokartur/ui/scroll-area`, and the scrollbars of every other area, which the web leaves to macOS.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{ScrollbarAxis, ScrollbarHandle, Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Axis, Bounds, Context, Div, ElementId, Entity, FocusHandle, Global, Hsla, KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollHandle, SharedString,
    Stateful, StyleRefinement, Window, black, canvas, div, linear_color_stop, linear_gradient, point, px, white,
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
    /// Its distance from the area's edge, and from the ends; at the far end from the other bar when that is there too.
    edge: f32,
    ends: f32,
    corner: f32,
    track: f32,
    /// How much of the thumb is not drawn at both its ends.
    trim: f32,
    /// The thumb's width and distance from the track's edge, and both once the pointer is over the track.
    thumb: (f32, f32),
    over: (f32, f32),
    shortest: f32,
    lingers: Duration,
}

const KIT: Measures = Measures { edge: 1., ends: 3., corner: 13., track: 11., trim: 0., thumb: (5., 3.), over: (7., 2.), shortest: 28., lingers: Duration::from_millis(900) };
/// Measured in Chromium on macOS 27.
const SYSTEM: Measures = Measures { edge: 0., ends: 0., corner: 16., track: 16., trim: 2., thumb: (7., 2.), over: (11., 2.), shortest: 26., lingers: Duration::from_millis(500) };

struct Drag {
    axis: Axis,
    from: Point<Pixels>,
    offset: Point<Pixels>,
}

#[derive(Default)]
pub struct State {
    /// The pointer is over the area, or over the track of an axis, which covers the area.
    over: bool,
    over_track: Option<Axis>,
    /// The system's bar the pointer was over, which stays wide until it is gone.
    wide: Option<Axis>,
    drag: Option<Drag>,
    seen: Option<Point<Pixels>>,
    scrolled: bool,
    asleep: Option<gpui_kit::Task<()>>,
    glide: Option<(Axis, Glide)>,
}

impl State {
    /// Shows the bars for as long as they linger.
    fn wake(&mut self, lingers: Duration, cx: &mut Context<State>) {
        self.scrolled = true;
        self.asleep = Some(cx.spawn(async move |state, cx| {
            cx.background_executor().timer(lingers).await;
            let _ = state.update(cx, |state: &mut State, cx| {
                state.scrolled = false;
                cx.notify();
            });
        }));
    }
}

/// How far a press beside the thumb or a key goes in a view of `view` px, as in Chromium.
fn page(view: f32) -> f32 {
    (view * 0.875).max(view - 40.)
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

/// Moves an area that is on its way.
fn glide(state: &Entity<State>, handle: &dyn ScrollbarHandle, window: &mut Window, cx: &mut App) {
    let Some((axis, glide)) = state.read(cx).glide else { return };
    let (at, there) = glide.at(cx.background_executor().now());
    handle.set_offset(moved(handle, axis, px(-at)));
    if there {
        state.update(cx, |state, _| state.glide = None);
    } else {
        window.request_animation_frame();
    }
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
        let system = kind == Kind::System;
        let measures = if system { &SYSTEM } else { &KIT };
        glide(&state, &*handle, window, cx);
        let offset = handle.offset();
        if state.read(cx).seen != Some(offset) {
            state.update(cx, |state, cx| {
                // The first sight of it is no scroll.
                if state.seen.replace(offset).is_some() {
                    state.wake(measures.lingers, cx);
                }
            });
        }
        let (dragged, wide, shown) = {
            let state = state.read(cx);
            let dragged = state.drag.as_ref().map(|drag| drag.axis);
            (dragged, state.over_track.or(state.wide), state.scrolled || dragged.is_some() || state.over_track.is_some() || state.over && !system)
        };
        let (lasts, curve) = if shown { (duration::FAST, motion::STANDARD) } else { (duration::CONSIDERED, if system { motion::IN_OUT } else { motion::STANDARD }) };
        let opacity = transition(part(&id, "shown"), if shown { 1. } else { 0. }, Transition::new(lasts).easing(motion::easing(curve)), window, cx);
        // The system's are there at once.
        let opacity = if system && shown { 1. } else { opacity };
        if opacity == 0. && state.read(cx).wide.is_some() {
            state.update(cx, |state, _| state.wide = None);
        }

        // The kit leaves room for the other bar even when there is nothing to scroll that way.
        let both = axis.is_both() && (!system || [Axis::Vertical, Axis::Horizontal].iter().all(|of| hidden(&*handle, *of) > px(0.5)));
        let track_length = move |view: f32| view - measures.ends - if both { measures.corner } else { measures.ends };
        let bounds = handle.viewport_bounds();
        let bars: Vec<_> = [Axis::Vertical, Axis::Horizontal]
            .into_iter()
            .filter(|of| if *of == Axis::Vertical { axis.has_vertical() } else { axis.has_horizontal() })
            .filter(|of| opacity > 0. && hidden(&*handle, *of) > px(0.5))
            .map(|of| {
                let held = dragged == Some(of) || wide == Some(of);
                let id = |vertical, horizontal| part(&id, along(of, horizontal, vertical));
                let grown = Transition::new(duration::FAST).easing(motion::easing(motion::STANDARD));
                let grown = transition(id("tall", "wide"), if held { 1. } else { 0. }, grown, window, cx);
                let between = |(from, to): (f32, f32)| from + (to - from) * grown;
                let (width, inset) = (between((measures.thumb.0, measures.over.0)), between((measures.thumb.1, measures.over.1)));
                let view = f32::from(along(of, bounds.size.width, bounds.size.height));
                let length = track_length(view);
                let (start, size) = thumb(length, view, view + f32::from(hidden(&*handle, of)), -f32::from(along(of, offset.x, offset.y)), measures.shortest);
                let tokens = look(cx);
                let ink = if tokens.dark { white() } else { black() };
                let pill = div().absolute().rounded_full().bg(if system { fade(ink, 0.5) } else { fade(tokens.foreground, between((0.3, 0.46))) });
                // The system begins its thumb at a whole pixel of the screen.
                let scale = window.scale_factor();
                let begin = if system { (start * scale).floor() / scale } else { start };
                let (from, drawn) = (begin + measures.trim, size - 2. * measures.trim);
                let track = div().id(id("track", "track across")).absolute().occlude().opacity(opacity);
                // The track the system draws under a wide thumb, with a line at both its sides.
                let ground = (system && held).then(|| {
                    let (back, inner, outer) = if tokens.dark { (0.12, 0.175, 0.13) } else { (0.02, 0.102, 0.055) };
                    let line = |alpha| div().absolute().bg(fade(ink, alpha));
                    let lines = if of == Axis::Vertical {
                        [line(inner).left_0(), line(outer).right_0()].map(|line| line.top_0().bottom_0().w(px(1.)))
                    } else {
                        [line(inner).top_0(), line(outer).bottom_0()].map(|line| line.left_0().right_0().h(px(1.)))
                    };
                    div().absolute().inset_0().bg(fade(ink, back)).children(lines)
                });
                let (track, pill) = if of == Axis::Vertical {
                    (track.top(px(measures.ends)).right(px(measures.edge)).w(px(measures.track)).h(px(length)), pill.top(px(from)).h(px(drawn)).right(px(inset)).w(px(width)))
                } else {
                    (track.left(px(measures.ends)).bottom(px(measures.edge)).h(px(measures.track)).w(px(length)), pill.left(px(from)).w(px(drawn)).bottom(px(inset)).h(px(width)))
                };
                let (hovered, pressed, handle) = (state.clone(), state.clone(), handle.clone());
                track
                    .on_hover(move |over, _, cx| {
                        hovered.update(cx, |state, cx| {
                            if *over {
                                state.over_track = Some(of);
                                state.wide = system.then_some(of);
                            } else if state.over_track == Some(of) {
                                state.over_track = None;
                                if system {
                                    state.wake(measures.lingers, cx);
                                }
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
                                let step = if system { page(view) } else { view * 0.9 };
                                let to = if at < start { from - step } else { from + step };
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
                    .children(ground)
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
                root.child(canvas(
                    |_, _, _| (),
                    move |_: Bounds<Pixels>, (), window, _| {
                        let (drag, drop) = (state.clone(), state.clone());
                        let (to, done) = (handle.clone(), handle.clone());
                        window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                            drag.update(cx, |state, cx| {
                                let Some(drag) = &state.drag else { return };
                                let view = f32::from(along(drag.axis, bounds.size.width, bounds.size.height));
                                let length = track_length(view);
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
                    },
                ))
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
    role: Role,
    cells: Option<(usize, usize)>,
    ground: Option<Hsla>,
    handle: Option<ScrollHandle>,
    focus: Option<FocusHandle>,
    stop: bool,
    wide: bool,
    head: Option<AnyElement>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ScrollArea {
    /// `ScrollArea` of the kit, which fades into `ground`, the color behind it.
    pub fn new(id: impl Into<ElementId>, axis: ScrollbarAxis, ground: Hsla) -> ScrollArea {
        ScrollArea { kind: Kind::Kit, ground: Some(ground), stop: true, ..ScrollArea::plain(id, axis) }
    }

    /// `overflow: auto`, with the system's scrollbars and no fade.
    pub fn plain(id: impl Into<ElementId>, axis: ScrollbarAxis) -> ScrollArea {
        ScrollArea {
            id: id.into(),
            axis,
            kind: Kind::System,
            name: None,
            role: Role::Region,
            cells: None,
            ground: None,
            handle: None,
            focus: None,
            stop: false,
            wide: false,
            head: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// What it holds, for a screen reader.
    pub fn name(mut self, name: impl Into<SharedString>) -> ScrollArea {
        self.name = Some(name.into());
        self
    }

    /// What it is, when that is more than a part of the page: a document, a grid.
    pub fn role(mut self, role: Role) -> ScrollArea {
        self.role = role;
        self
    }

    /// How many rows and columns a table has with its head, of which only some are drawn.
    pub fn cells(mut self, rows: usize, columns: usize) -> ScrollArea {
        self.cells = Some((rows, columns));
        self
    }

    /// The Tab key stops at a plain area too: Chromium does so when nothing in it can have the focus.
    pub fn focusable(mut self) -> ScrollArea {
        self.stop = true;
        self
    }

    /// Its content is as wide as it wants to be, not as the area: without this only a width of its own makes it scroll
    /// sideways.
    pub fn wide(mut self) -> ScrollArea {
        self.wide = true;
        self
    }

    /// A row that stays at the top while the rest goes under it: the content leaves room for it. It goes along sideways.
    pub fn head(mut self, head: impl IntoElement) -> ScrollArea {
        self.head = Some(head.into_any_element());
        self
    }

    /// To scroll it from outside.
    pub fn track_scroll(mut self, handle: &ScrollHandle) -> ScrollArea {
        self.handle = Some(handle.clone());
        self
    }

    /// To give it the keyboard from outside.
    pub fn track_focus(mut self, focus: &FocusHandle) -> ScrollArea {
        self.focus = Some(focus.clone());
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
    let page = page(view);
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

/// The places in an area that write with the keys or move a cursor of their own.
const OWN_KEYS: [&str; 11] = ["Input", "Editor", "Terminal", "Browser", "DeviceScreen", "Menu", "Select", "Combobox", "List", "Tree", "Slider"];

type Scroll = Box<dyn FnOnce(&mut Window, &mut App)>;

/// What the key that is pressed now scrolls once nothing in the window took it, as a browser does last of all.
#[derive(Default)]
struct Last(Option<Scroll>);

impl Global for Last {}

pub fn install(cx: &mut App) {
    cx.intercept_keystrokes(|_, _, cx| cx.default_global::<Last>().0 = None).detach();
    cx.observe_keystrokes(|event, window, cx| {
        let scroll = cx.default_global::<Last>().0.take();
        if let Some(scroll) = scroll.filter(|_| event.action.is_none()) {
            scroll(window, cx);
            cx.stop_propagation();
            window.prevent_default();
        }
    })
    .detach();
}

/// `area` scrolls by the keys that what has the focus in it does not take, as in a page. With no way to go it leaves them
/// to the area around it. `state` is that of its scrollbars, which move it smoothly.
pub fn by_keys(area: Stateful<Div>, focus: &FocusHandle, handle: &ScrollHandle, state: Option<Entity<State>>) -> Stateful<Div> {
    let (focus, handle) = (focus.clone(), handle.clone());
    area.on_key_down(move |event, window, cx| {
        // A button inside is pressed with the space bar.
        let own = || event.keystroke.key == "space" || window.context_stack().iter().any(|context| OWN_KEYS.iter().any(|own| context.contains(own)));
        // The nearest area goes first.
        if cx.default_global::<Last>().0.is_some() || (!focus.is_focused(window) && own()) {
            return;
        }
        let (offset, most, view) = (handle.offset(), handle.max_offset(), handle.bounds().size);
        let going = state.as_ref().and_then(|state| state.read(cx).glide);
        let to = [Axis::Vertical, Axis::Horizontal].into_iter().find_map(|of| {
            let vertical = of == Axis::Vertical;
            let at = -f32::from(along(of, offset.x, offset.y));
            // A second press goes on from where the first one leads.
            let from = going.filter(|(axis, _)| *axis == of).map_or(at, |(_, glide)| glide.end());
            let to = key_scroll(event, vertical, from, along(of, view.width, view.height).into(), along(of, most.x, most.y).into())?;
            ((to - from).abs() > 0.5 || (from - at).abs() > 0.5).then_some((of, at, to))
        });
        let Some((of, at, to)) = to else { return };
        let (state, handle) = (state.clone(), handle.clone());
        cx.default_global::<Last>().0 = Some(Box::new(move |window, cx| match state {
            Some(state) if !look(cx).reduced_motion => {
                let now = cx.background_executor().now();
                state.update(cx, |state, cx| {
                    state.glide = Some((of, Glide::new(at, to, now)));
                    cx.notify();
                });
            }
            _ => {
                handle.set_offset(moved(&handle, of, px(-to)));
                window.refresh();
            }
        }));
    })
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ScrollArea { id, axis, kind, name, role, cells, ground, handle, focus, stop, wide, head, children, style } = self;
        let handle = handle.unwrap_or_else(|| window.use_keyed_state(part(&id, "scroll"), cx, |_, _| ScrollHandle::new()).read(cx).clone());
        let focus = focus.unwrap_or_else(|| window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone());
        // The kit's area cuts its own ring off.
        let ring = (kind == Kind::System && focus_visible(&focus, window)).then(|| focus_ring(radius::MD, 0., 1., cx));
        let state = window.use_keyed_state(part(&part(&id, "scrollbars"), "bars"), cx, |_, _| State::default());
        glide(&state, &handle, window, cx);
        let (offset, most) = (handle.offset(), handle.max_offset());
        let head = head.map(|head| div().absolute().top_0().left_0().right_0().overflow_hidden().child(div().relative().left(offset.x).child(head)));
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
        let mut root = div().relative().flex().flex_col().min_w_0().min_h_0();
        root.style().refine(&style);
        let mut area = div().id(id);
        // A wheel moves both ways at once, and a way that does not scroll only in the kit's row, which it moves sideways.
        area.style().allow_concurrent_scroll = Some(true);
        area.style().restrict_scroll_to_axis = Some(!axis.is_both() && (kind == Kind::System || axis.has_vertical()));
        root.child(
            by_keys(super::sideways::keeps(area, &handle), &focus, &handle, Some(state))
                .track_focus(&focus.tab_stop(stop))
                .when_some(name, |area, name| area.role(role).aria_label(name))
                .when_some(cells, |area, (rows, columns)| area.aria_row_count(rows).aria_column_count(columns))
                .flex_1()
                .min_w_0()
                .min_h_0()
                .when(axis.has_vertical(), |area| area.overflow_y_scroll())
                .when(axis.has_horizontal(), |area| area.overflow_x_scroll())
                .map(|area| if wide { area.flex().child(div().flex_none().min_w_full().children(children)) } else { area.children(children) }),
        )
        .children(fades.into_iter().flatten().flatten())
        .children(head)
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
