//! `@rokartur/ui/toast-stack`: short messages in the window's corner, the newest in front of the others.
//!
//! ```ignore
//! let id = show(Toast::loading("Cloning agent").action("Cancel", |_, _, cx| …), window, cx);
//! show(Toast::success("Cloned agent").id(id), window, cx); // The same toast says something else.
//! ```
//!
//! The workspace has [`stack`] among its children; what is shown before that waits for it.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::base::{self, TOP_PRIORITY};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Context, DispatchPhase, ElementId, Entity, FocusHandle, Global, Hitbox, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, PressPace, Role, SharedString, Task, Window, WindowId, canvas, div, point, px, size, transparent_black,
};

use super::overlay::{Kind as LayerKind, Layer, ease_standard};
use super::{focus_ring, focus_visible, label, motion, spinner};
use crate::i18n::tr;
use crate::look::page::length;
use crate::look::{duration, floating, look, radius, raised, text};
use crate::ui::icons::icon;
use crate::ui::popup;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Success,
    #[default]
    Info,
    Warning,
    Error,
    /// Waits for an update.
    Loading,
}

type Act = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// How long a toast stays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stays {
    /// As long as it takes to read it.
    #[default]
    ToRead,
    For(Duration),
    UntilClosed,
}

/// What a toast says.
#[derive(Clone, Default)]
pub struct Toast {
    id: Option<SharedString>,
    kind: Kind,
    title: SharedString,
    description: Option<SharedString>,
    action: Option<(SharedString, Act)>,
    dismiss: Option<SharedString>,
    stays: Stays,
    closed: Option<Act>,
}

impl Toast {
    pub fn new(kind: Kind, title: impl Into<SharedString>) -> Toast {
        Toast { kind, title: title.into(), ..Toast::default() }
    }

    pub fn success(title: impl Into<SharedString>) -> Toast {
        Toast::new(Kind::Success, title)
    }

    pub fn info(title: impl Into<SharedString>) -> Toast {
        Toast::new(Kind::Info, title)
    }

    pub fn warning(title: impl Into<SharedString>) -> Toast {
        Toast::new(Kind::Warning, title)
    }

    pub fn error(title: impl Into<SharedString>) -> Toast {
        Toast::new(Kind::Error, title)
    }

    pub fn loading(title: impl Into<SharedString>) -> Toast {
        Toast::new(Kind::Loading, title)
    }

    /// Says it in the toast of this id if that is still shown, and starts its time over.
    pub fn id(mut self, id: impl Into<SharedString>) -> Toast {
        self.id = Some(id.into());
        self
    }

    pub fn description(mut self, text: impl Into<SharedString>) -> Toast {
        self.description = Some(text.into()).filter(|text: &SharedString| !text.is_empty());
        self
    }

    /// A button. The toast closes after it, unless the handler shows another one of the same id.
    pub fn action(mut self, label: impl Into<SharedString>, act: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Toast {
        self.action = Some((label.into(), Rc::new(act)));
        self
    }

    /// A second button, which only closes it.
    pub fn dismiss(mut self, label: impl Into<SharedString>) -> Toast {
        self.dismiss = Some(label.into());
        self
    }

    pub fn stays(mut self, stays: Stays) -> Toast {
        self.stays = stays;
        self
    }

    /// Called when a person closed it, not when its time ran out or the code dismissed it.
    pub fn on_close(mut self, closed: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Toast {
        self.closed = Some(Rc::new(closed));
        self
    }
}

/// `durationFor`: none stays until it is closed.
fn time_for(toast: &Toast) -> Option<Duration> {
    match toast.stays {
        Stays::For(time) => return Some(time),
        Stays::UntilClosed => return None,
        Stays::ToRead => {}
    }
    if toast.kind == Kind::Loading || toast.kind == Kind::Error && toast.action.is_some() {
        return None;
    }
    let letters = toast.title.chars().count() + toast.description.as_ref().map_or(0, |text| text.chars().count());
    let read = (1800 + 55 * letters as u64).clamp(4000, 10000);
    let read = if matches!(toast.kind, Kind::Warning | Kind::Error) { read * 3 / 2 } else { read };
    Some(Duration::from_millis(if toast.action.is_some() { read.max(6000) } else { read }))
}

/// The most toasts one stack has; an older one makes room.
const LIMIT: usize = 5;
/// Of those, how many are seen.
const SEEN: usize = 3;
/// Each tucked toast shows this many pixels above the one in front of it.
const PEEK: f32 = 14.;
const GAP: f32 = 10.;
/// How much smaller each tucked toast is.
const STEP: f32 = 0.05;
/// A swipe this far has faded most of the way out.
const SWIPED: f32 = 280.;

/// Its buttons, `[transition:scale…]` and `active:duration-instant`.
const PRESSED: PressPace = PressPace::Eased { down: duration::INSTANT, colors: Some(duration::INSTANT) };

/// How long the button takes to come or go.
const FOLD: Duration = Duration::from_millis(350);

const STACK: motion::Spring = motion::Spring::new(Duration::from_millis(312)).with_epsilon(0.1);
const SNAPPY: motion::Spring = motion::Spring::new(Duration::from_millis(192)).with_epsilon(0.1);
const THROWN: motion::Spring = motion::Spring::new(Duration::from_millis(269)).with_epsilon(0.1);

/// One toast of the stack.
struct Shown {
    id: SharedString,
    key: usize,
    toast: Toast,
    /// How much of its time is left, counted down only while it is in front and nobody looks at it.
    left: Option<Duration>,
    version: usize,
    height: Pixels,
    act: FocusHandle,
    close: FocusHandle,
    card: FocusHandle,
}

/// A closed toast on its way out.
struct Leaving {
    shown: Shown,
    at: Instant,
    from: Target,
    /// It sinks towards the edge if it was in front, and flies on if it was thrown.
    sinks: bool,
    swiped: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Target {
    /// Of its bottom over the stack's.
    up: f32,
    scale: f32,
    height: f32,
    opacity: f32,
    content: f32,
}

/// `layoutStack`: tucked toasts have the height of the front one, so that their edges line up; open, each has its own.
/// The stack is as high as its toasts with the gaps, so the pointer can go from one to another.
fn lay_out(heights: &[f32], open: bool) -> (Vec<Target>, f32) {
    let front = heights.first().copied().unwrap_or(0.);
    let mut up = 0.;
    let targets: Vec<Target> = heights
        .iter()
        .enumerate()
        .map(|(index, &height)| {
            let opacity = if index < SEEN { 1. } else { 0. };
            if open {
                let target = Target { up, scale: 1., height, opacity, content: 1. };
                up += if index < SEEN { height + GAP } else { 0. };
                return target;
            }
            let depth = index.min(SEEN) as f32;
            Target { up: PEEK * depth, scale: 1. - STEP * depth, height: front, opacity, content: if index == 0 { 1. } else { 0. } }
        })
        .collect();
    let height = match heights.len() {
        0 => 0.,
        _ if open => up - GAP,
        count => front + PEEK * (count.min(SEEN) - 1) as f32,
    };
    (targets, height)
}

struct Drag {
    key: usize,
    start: Point<Pixels>,
    origin: f32,
    active: bool,
    samples: Vec<(Instant, f32)>,
}

/// The toasts of one window.
pub struct Toasts {
    toasts: Vec<Shown>,
    leaving: Vec<Leaving>,
    last: usize,
    hovered: bool,
    /// Opened with the keyboard, for as long as it is in the stack.
    entered: bool,
    returns: Option<FocusHandle>,
    drag: Option<Drag>,
    /// How far aside each toast is.
    aside: HashMap<usize, f32>,
    /// The toast whose time runs, as key and version, and since when.
    runs: Option<(usize, usize, Instant, Task<()>)>,
    layer: Option<Rc<Layer>>,
}

#[derive(Default)]
struct Stacks(HashMap<WindowId, Entity<Toasts>>);

impl Global for Stacks {}

pub fn install(cx: &mut App) {
    cx.set_global(Stacks::default());
    // Alt+T, wherever the focus is.
    cx.intercept_keystrokes(|event, window, cx| {
        let keys = &event.keystroke;
        if keys.key != "t" || !keys.modifiers.alt || keys.modifiers.platform || keys.modifiers.control {
            return;
        }
        let Some(stack) = cx.global::<Stacks>().0.get(&window.window_handle().window_id()).cloned() else { return };
        if stack.update(cx, |stack, cx| stack.enter(window, cx)) {
            cx.stop_propagation();
        }
    })
    .detach();
    cx.on_window_closed(|cx, window| {
        cx.global_mut::<Stacks>().0.remove(&window);
    })
    .detach();
}

/// The window's stack, to place anywhere among the children of its first view: it draws itself in the corner.
pub fn stack(window: &mut Window, cx: &mut App) -> Entity<Toasts> {
    let id = window.window_handle().window_id();
    if let Some(stack) = cx.default_global::<Stacks>().0.get(&id) {
        return stack.clone();
    }
    let stack = cx.new(|cx| {
        cx.observe_window_visibility(window, |_: &mut Toasts, _, _, cx| cx.notify()).detach();
        Toasts { toasts: Vec::new(), leaving: Vec::new(), last: 0, hovered: false, entered: false, returns: None, drag: None, aside: HashMap::new(), runs: None, layer: None }
    });
    cx.global_mut::<Stacks>().0.insert(id, stack.clone());
    stack
}

/// Shows a toast, or changes the one with its id. The id comes back, to change or dismiss it by.
pub fn show(toast: Toast, window: &mut Window, cx: &mut App) -> SharedString {
    stack(window, cx).update(cx, |stack, cx| stack.show(toast, cx))
}

/// Whether the toast is still there.
pub fn shows(id: &str, window: &mut Window, cx: &mut App) -> bool {
    stack(window, cx).read(cx).toasts.iter().any(|shown| shown.id == id)
}

pub fn dismiss(id: &str, window: &mut Window, cx: &mut App) {
    stack(window, cx).update(cx, |stack, cx| {
        if let Some(key) = stack.toasts.iter().find(|shown| shown.id == id).map(|shown| shown.key) {
            stack.remove(key, window, cx);
        }
    });
}

impl Toasts {
    fn show(&mut self, toast: Toast, cx: &mut Context<Toasts>) -> SharedString {
        cx.notify();
        let left = time_for(&toast);
        if let Some(shown) = self.toasts.iter_mut().find(|shown| Some(&shown.id) == toast.id.as_ref()) {
            shown.version += 1;
            (shown.left, shown.toast) = (left, toast);
            return shown.id.clone();
        }
        self.last += 1;
        let id = toast.id.clone().unwrap_or_else(|| format!("toast-{}", self.last).into());
        let shown = Shown { id: id.clone(), key: self.last, toast, left, version: 0, height: px(0.), act: cx.focus_handle(), close: cx.focus_handle(), card: cx.focus_handle() };
        self.toasts.insert(0, shown);
        self.toasts.truncate(LIMIT);
        id
    }

    fn remove(&mut self, key: usize, window: &mut Window, cx: &mut Context<Toasts>) {
        let Some(index) = self.toasts.iter().position(|shown| shown.key == key) else { return };
        let from = self.targets().0[index];
        let shown = self.toasts.remove(index);
        if shown.card.contains_focused(window, cx) {
            // The keyboard goes on to the next toast, and from the last one back to where it came from.
            let next = self.toasts.get(index).or(self.toasts.last());
            match next.map(|shown| shown.first().clone()).filter(|_| self.entered).or(self.returns.take()) {
                Some(focus) => focus.focus(window, cx),
                None => window.blur(cx),
            }
        }
        let swiped = self.aside.get(&key).copied().unwrap_or(0.);
        self.leaving.push(Leaving { shown, at: cx.background_executor().now(), from, sinks: index == 0 && swiped == 0., swiped });
        cx.notify();
    }

    /// Closed by a person.
    fn close(&mut self, key: usize, window: &mut Window, cx: &mut Context<Toasts>) {
        let closed = self.toasts.iter().find(|shown| shown.key == key).and_then(|shown| Some((shown.toast.closed.clone()?, shown.id.clone())));
        self.remove(key, window, cx);
        if let Some((closed, id)) = closed {
            window.defer(cx, move |window, cx| closed(&id, window, cx));
        }
    }

    fn act(stack: &Entity<Toasts>, key: usize, window: &mut Window, cx: &mut App) {
        let Some(shown) = stack.read(cx).toasts.iter().find(|shown| shown.key == key) else { return };
        let (id, version, close) = (shown.id.clone(), shown.version, shown.close.clone());
        let Some((_, act)) = shown.toast.action.clone() else { return };
        let keyboard = focus_visible(&shown.act, window);
        act(&id, window, cx);
        stack.update(cx, |stack, cx| match stack.toasts.iter().find(|shown| shown.key == key) {
            Some(shown) if shown.version == version => stack.remove(key, window, cx),
            // What was pressed may be gone from the toast that stays.
            Some(shown) if keyboard && shown.toast.action.is_none() => close.focus(window, cx),
            _ => {}
        });
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Toasts>) -> bool {
        let Some(front) = self.toasts.first() else { return false };
        if !self.toasts.iter().any(|shown| shown.card.contains_focused(window, cx)) {
            self.returns = window.focused(cx);
        }
        front.first().focus(window, cx);
        self.entered = true;
        cx.notify();
        true
    }

    fn targets(&self) -> (Vec<Target>, f32) {
        let heights: Vec<f32> = self.toasts.iter().map(|shown| shown.height.into()).collect();
        lay_out(&heights, self.open())
    }

    fn open(&self) -> bool {
        !self.toasts.is_empty() && (self.hovered || self.entered)
    }

    /// Runs the clock of the toast in front, unless somebody reads the stack or nobody can see it.
    fn run(&mut self, window: &mut Window, cx: &mut Context<Toasts>) {
        let paused = self.open() || self.drag.as_ref().is_some_and(|drag| drag.active) || !window.is_visible();
        let now = cx.background_executor().now();
        let wanted = self.toasts.first().filter(|_| !paused).and_then(|shown| Some((shown.key, shown.version, shown.left?)));
        if self.runs.as_ref().map(|runs| (runs.0, runs.1)) == wanted.map(|wanted| (wanted.0, wanted.1)) {
            return;
        }
        if let Some((key, version, since, _)) = self.runs.take()
            && let Some(shown) = self.toasts.iter_mut().find(|shown| shown.key == key && shown.version == version)
        {
            shown.left = shown.left.map(|left| left.saturating_sub(now - since));
        }
        self.runs = wanted.map(|(key, version, left)| {
            let task = cx.spawn_in(window, async move |stack, cx| {
                cx.background_executor().timer(left).await;
                let _ = stack.update_in(cx, |stack, window, cx| {
                    stack.runs = None;
                    stack.remove(key, window, cx);
                });
            });
            (key, version, now, task)
        });
    }

    fn dragged(&mut self, at: Point<Pixels>, width: f32, now: Instant, cx: &mut Context<Toasts>) {
        let Some(drag) = &mut self.drag else { return };
        if !drag.active {
            let moved = at - drag.start;
            if moved.magnitude() < 6. {
                return;
            }
            if moved.y.abs() > moved.x.abs() {
                self.drag = None;
                return;
            }
            // It follows from here, so that it does not jump by the way that made this a swipe.
            (drag.active, drag.start) = (true, at);
        }
        let raw = drag.origin + f32::from(at.x - drag.start.x);
        // To the left is the wrong way, and it resists.
        self.aside.insert(drag.key, if raw >= 0. { raw } else { -(1. - 1. / (-raw * 0.55 / width + 1.)) * width });
        drag.samples.push((now, raw));
        while drag.samples.len() > 2 && now - drag.samples[0].0 > Duration::from_millis(100) {
            drag.samples.remove(0);
        }
        cx.notify();
    }

    fn let_go(&mut self, width: f32, now: Instant, window: &mut Window, cx: &mut Context<Toasts>) {
        let Some(drag) = self.drag.take().filter(|drag| drag.active) else { return };
        cx.notify();
        let speed = match (drag.samples.first(), drag.samples.last()) {
            (Some(first), Some(last)) if last.0 > first.0 && now - last.0 <= Duration::from_millis(40) => (last.1 - first.1) / (last.0 - first.0).as_secs_f32(),
            _ => 0.,
        };
        let aside = self.aside.get(&drag.key).copied().unwrap_or(0.);
        // Where it would come to rest if it were thrown.
        if aside > 0. && speed > -200. && aside + speed / 1000. * 99. > width / 2. {
            self.close(drag.key, window, cx);
        } else {
            self.aside.remove(&drag.key);
        }
    }
}

impl Shown {
    /// The first of its buttons.
    fn first(&self) -> &FocusHandle {
        if self.toast.action.is_some() { &self.act } else { &self.close }
    }
}

impl Render for Toasts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Toasts>) -> impl IntoElement {
        if self.toasts.is_empty() {
            (self.hovered, self.entered) = (false, false);
        }
        self.entered = self.entered && self.toasts.iter().any(|shown| shown.card.contains_focused(window, cx))
            || window.last_input_was_keyboard() && self.toasts.iter().any(|shown| shown.card.contains_focused(window, cx));
        self.run(window, cx);
        let shown = !self.toasts.is_empty() || !self.leaving.is_empty();
        if !shown {
            self.layer = None;
        } else if self.layer.is_none() {
            let focus = cx.focus_handle();
            self.layer = Some(Layer::open(LayerKind::Toasts, &focus, None, Box::new(|_, _, _| {}), window, cx));
        }
        let stack = cx.entity();
        div().when(shown, |root| {
            root.child(
                canvas(
                    move |_, window, cx| {
                        let viewport = window.viewport_size();
                        let mut cards = Cards { stack }.into_any_element();
                        cards.layout_as_root(viewport.map(AvailableSpace::Definite), window, cx);
                        window.defer_draw(cards, Point::default(), TOP_PRIORITY, None);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_0(),
            )
        })
    }
}

/// Lays the toasts out over the window: how high each is decides where the others are.
struct Cards {
    stack: Entity<Toasts>,
}

impl gpui_kit::Element for Cards {
    type RequestLayoutState = ();
    type PrepaintState = (Vec<AnyElement>, Hitbox, f32);

    fn id(&self) -> Option<ElementId> {
        Some("toasts".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui_kit::GlobalElementId>, _: Option<&gpui_kit::InspectorElementId>, window: &mut Window, cx: &mut App) -> (gpui_kit::LayoutId, ()) {
        (window.request_layout(gpui_kit::Style::default(), None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> (Vec<AnyElement>, Hitbox, f32) {
        let stack = self.stack.clone();
        let viewport = window.viewport_size();
        let wide = f32::from(viewport.width).min(360. + 2. * 12.) - 24.;
        // A narrow window has it in the middle, and closer to its edge.
        let narrow = crate::look::page_width(window, cx) <= 480.;
        let left = if narrow { (f32::from(viewport.width) - wide) / 2. } else { f32::from(viewport.width) - 16. - wide };
        let bottom = f32::from(viewport.height) - if narrow { 12. } else { 16. };
        let keys: Vec<usize> = stack.read(cx).toasts.iter().map(|shown| shown.key).collect();
        for (index, key) in keys.iter().enumerate() {
            let plain = Target { up: 0., scale: 1., height: 0., opacity: 1., content: 1. };
            let height = card(&stack, index, *key, plain, 1., window, cx).layout_as_root(size(AvailableSpace::Definite(px(wide)), AvailableSpace::MinContent), window, cx).height;
            stack.update(cx, |stack, _| stack.toasts[index].height = height);
        }
        let (targets, high) = stack.read(cx).targets();
        let list = Bounds::new(point(px(left), px(bottom - high)), size(px(wide), px(high)));
        let hitbox = window.insert_hitbox(list, HitboxBehavior::Normal);
        if let Some(layer) = &stack.read(cx).layer {
            *layer.bounds.borrow_mut() = vec![list];
        }
        let reduced = look(cx).reduced_motion;
        let mut drawn = Vec::new();
        // The oldest first, so that the newest is over them.
        for (index, key) in keys.into_iter().enumerate().rev() {
            let target = targets[index];
            let part = |name: &'static str| ElementId::NamedInteger(name.into(), key as u64);
            let born = window.use_keyed_state(part("born"), cx, |_, _| false);
            let entering = !born.read(cx);
            if entering {
                born.update(cx, |born, cx| {
                    *born = true;
                    cx.notify();
                });
            }
            let start = entering && !reduced;
            let stiff = STACK.with_travel(!reduced);
            let fades = |time| Transition::new(time).easing(ease_standard());
            let now = Target {
                up: motion::spring(part("up"), if start { target.up - target.height } else { target.up }, stiff, window, cx),
                scale: motion::spring(part("scale"), target.scale, stiff.with_epsilon(0.001), window, cx),
                height: motion::spring(part("height"), target.height, stiff, window, cx),
                opacity: transition(part("opacity"), if entering { 0. } else { target.opacity }, fades(duration::STANDARD), window, cx),
                content: transition(part("content"), target.content, fades(duration::FAST), window, cx),
            };
            let dragging = stack.read(cx).drag.as_ref().is_some_and(|drag| drag.active && drag.key == key);
            let to = stack.read(cx).aside.get(&key).copied().unwrap_or(0.);
            let aside = motion::spring(part("aside"), to, SNAPPY.with_travel(!dragging && !reduced), window, cx);
            let fade = 1. - (aside / SWIPED).clamp(0., 1.) * 0.75;
            drawn.push(place(card(&stack, index, key, now, fade, window, cx), now, aside, left, wide, bottom, window, cx));
        }
        self.leave(left, wide, bottom, &mut drawn, window, cx);
        (drawn, hitbox, wide)
    }

    fn paint(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        (cards, hitbox, wide): &mut (Vec<AnyElement>, Hitbox, f32),
        window: &mut Window,
        cx: &mut App,
    ) {
        for card in cards {
            card.paint(window, cx);
        }
        let (stack, hitbox, wide) = (self.stack.downgrade(), hitbox.clone(), *wide);
        window.on_mouse_event({
            let stack = stack.clone();
            move |event: &MouseMoveEvent, phase: DispatchPhase, _, cx| {
                if !phase.capture() {
                    return;
                }
                let _ = stack.update(cx, |stack, cx| {
                    let hovered = hitbox.bounds.contains(&event.position);
                    if stack.hovered != hovered {
                        stack.hovered = hovered;
                        cx.notify();
                    }
                    let now = cx.background_executor().now();
                    stack.dragged(event.position, wide, now, cx);
                });
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase: DispatchPhase, window, cx| {
            if phase.capture() && event.button == MouseButton::Left {
                let now = cx.background_executor().now();
                let _ = stack.update(cx, |stack, cx| stack.let_go(wide, now, window, cx));
            }
        });
    }
}

impl Cards {
    /// Draws those on their way out, and forgets those that are gone.
    #[allow(clippy::too_many_arguments)]
    fn leave(&self, left: f32, wide: f32, bottom: f32, drawn: &mut Vec<AnyElement>, window: &mut Window, cx: &mut App) {
        let reduced = look(cx).reduced_motion;
        let now = cx.background_executor().now();
        let gone = |leaving: &Leaving| {
            let time = match leaving.swiped > 0. {
                _ if reduced => duration::FAST,
                true => duration::EXIT,
                false => duration::STANDARD,
            };
            ((now - leaving.at).as_secs_f32() / time.as_secs_f32()).min(1.)
        };
        let leaving = self.stack.update(cx, |stack, _| {
            stack.leaving.retain(|leaving| gone(leaving) < 1.);
            std::mem::take(&mut stack.leaving)
        });
        if leaving.is_empty() {
            return;
        }
        window.request_animation_frame();
        for leaving in &leaving {
            let past = gone(leaving);
            let sunk = if leaving.sinks && !reduced { motion::easing(motion::EXIT).sample(past) } else { 0. };
            let to = if leaving.swiped > 0. && !reduced { wide + 40. } else { leaving.swiped };
            let aside = motion::spring(ElementId::NamedInteger("aside".into(), leaving.shown.key as u64), to, THROWN, window, cx);
            let target = Target {
                up: leaving.from.up - leaving.from.height * 0.6 * sunk,
                scale: leaving.from.scale + (0.97 - leaving.from.scale) * sunk,
                opacity: leaving.from.opacity * (1. - ease_standard().sample(past)),
                ..leaving.from
            };
            let fade = 1. - (aside / SWIPED).clamp(0., 1.) * 0.75;
            let card = surface(&leaving.shown.toast, None, leaving.sinks, target, fade, window, cx);
            drawn.push(place(card, target, aside, left, wide, bottom, window, cx));
        }
        self.stack.update(cx, |stack, _| stack.leaving.extend(leaving));
    }
}

#[allow(clippy::too_many_arguments)]
fn place(card: AnyElement, now: Target, aside: f32, left: f32, wide: f32, bottom: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let at = point(left + aside * now.scale, bottom - now.up - now.height);
    let whole = at.map(f32::floor);
    // A tucked toast is smaller around the middle of its top edge.
    let mut card = div().w(px(wide)).h(px(now.height)).scale_around(now.scale, point(0.5, 0.)).translate(px(at.x - whole.x), px(at.y - whole.y)).child(card).into_any_element();
    card.layout_as_root(size(AvailableSpace::Definite(px(wide)), AvailableSpace::Definite(px(now.height))), window, cx);
    card.prepaint_at(whole.map(px), window, cx);
    card
}

fn card(stack: &Entity<Toasts>, index: usize, key: usize, now: Target, fade: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let toast = stack.read(cx).toasts[index].toast.clone();
    let front = index == 0 || stack.read(cx).open();
    surface(&toast, Some((stack, key, index < SEEN)), front, now, fade, window, cx)
}

/// The card of a toast. Without its stack it is one on its way out, which does nothing.
fn surface(toast: &Toast, live: Option<(&Entity<Toasts>, usize, bool)>, front: bool, now: Target, fade: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = look(cx);
    let (border, back) = (colors.border, if front { colors.surface_raised } else { colors.surface_muted });
    let secondary = colors.text_secondary;
    let tint = match toast.kind {
        Kind::Success => colors.success,
        Kind::Info => colors.accent,
        Kind::Warning => colors.warning,
        Kind::Error => colors.danger,
        Kind::Loading => colors.text_muted,
    };
    let glyph = match toast.kind {
        Kind::Success => "circle-check",
        Kind::Info => "info",
        Kind::Warning => "triangle-alert",
        Kind::Error => "circle-x",
        Kind::Loading => "",
    };
    let turning = move |cx: &App| spinner::ring(15., 1.75, Duration::from_millis(800), tint, cx);
    // One that changes in place does so in motion; the two passes of a frame share it.
    let part = live.as_ref().map(|(_, key, _)| *key).map(|key| move |name: &'static str| ElementId::NamedInteger(name.into(), key as u64));
    let still = |glyph: &str, cx: &App| if glyph.is_empty() { turning(cx) } else { icon(glyph, length(18.)).into_any_element() };
    let mark = match part {
        Some(part) => {
            let ring = std::cell::Cell::new(Some(turning(cx)));
            let draw = |glyph: &SharedString| if glyph.is_empty() { ring.take().unwrap_or_else(|| div().into_any_element()) } else { icon(glyph, length(18.)).into_any_element() };
            motion::swap_icon(part("mark"), &glyph.into(), motion::STANDARD, draw, window, cx).into_any_element()
        }
        None => still(glyph, cx),
    };
    let say = |name: &'static str, words: SharedString, window: &mut Window, cx: &mut App| match part {
        Some(part) => motion::crossfade(part(name), &words, 14., motion::Leaves { comes: motion::STANDARD, ..motion::LEAVES }, |words| div().child(words), window, cx),
        None => div().child(words),
    };
    let title = say("title", toast.title.clone(), window, cx);
    // One that goes without another in its place leaves over what follows, and takes no room.
    let about = say("about", toast.description.clone().unwrap_or_default(), window, cx);
    let about = if toast.description.is_some() { about.mt(px(2.)) } else { about.h(px(0.)).top(px(2.)) };
    // The button folds its width away when the toast has nothing to press any more.
    let label = toast.action.as_ref().map(|(label, _)| label.clone());
    let folds = part.and_then(|part| motion::swapped(part("action"), &label.clone().unwrap_or_default(), FOLD, window, cx));
    let folds = folds.filter(|(was, _)| was.is_empty() != label.is_none());
    let label = label.or_else(|| folds.as_ref().map(|(was, _)| was.clone()));
    let live = live.filter(|(_, _, seen)| *seen);
    let shown =
        live.and_then(|(stack, key, _)| stack.read(cx).toasts.iter().find(|shown| shown.key == key).map(|shown| (stack.clone(), key, shown.card.clone(), shown.act.clone(), shown.close.clone())));
    let content = div()
        .flex()
        .items_start()
        .gap(px(10.))
        .py(px(10.))
        .pr(px(10.))
        .pl(px(12.))
        .fade(now.content)
        .child(div().flex().flex_none().w(px(18.)).h(px(20.)).items_center().justify_center().text_color(tint).child(mark))
        .child(
            text(div(), 400, 14., 20.)
                .flex_1()
                .min_w_0()
                .child(text(div(), 500, 14., 20.).child(title))
                // Its texts end up within a pixel of what the column has, which the page rounds in their favor.
                .child(div().mr(px(-1.)).text_color(secondary).child(about)),
        )
        .children(label.map(|label| {
            let whole = f32::from(label::width(label.clone(), 0., &label::styled(window, look(cx).sans.clone(), 500, 14., secondary), window)) + 22.;
            let act = shown.as_ref().map(|(stack, key, _, act, _)| (stack.clone(), *key, act.clone()));
            let button = button("act", label.clone(), true, act.as_ref().map(|act| &act.2), window, cx)
                .when_some(act, |button, (stack, key, _)| button.on_click(move |_, window, cx| Toasts::act(&stack, key, window, cx)))
                .child(label);
            div().flex().flex_none().justify_end().mt(px(-4.)).child(button).when_some(folds, |place, (was, elapsed)| {
                let (wide, seen) = (motion::sprung(elapsed, Duration::from_millis(200)), motion::along(elapsed, duration::FAST, motion::STANDARD));
                let (wide, seen) = if was.is_empty() { (wide, seen) } else { (1. - wide, 1. - seen) };
                place.overflow_hidden().w(px(whole * wide)).fade(seen)
            })
        }))
        .children(toast.dismiss.clone().map(|label| {
            let close = shown.as_ref().map(|(stack, key, ..)| (stack.clone(), *key));
            button("dismiss", label.clone(), false, None, window, cx)
                .when_some(close, |button, (stack, key)| button.on_click(move |_, window, cx| stack.update(cx, |stack, cx| stack.close(key, window, cx))))
                .mt(px(-4.))
                .child(label)
        }))
        .child({
            let close = shown.as_ref().map(|(stack, key, _, _, close)| (stack.clone(), *key, close.clone()));
            let (hover, foreground, muted) = (look(cx).surface_muted, look(cx).foreground, look(cx).text_muted);
            let ring = close.as_ref().filter(|close| focus_visible(&close.2, window)).map(|_| focus_ring(px(14.), 1., 1., cx));
            base::Button::new("close")
                .accessibility_label(tr("Dismiss notification", cx))
                .when_some(close, |button, (stack, key, focus)| button.track_focus(&focus).on_click(move |_, window, cx| stack.update(cx, |stack, cx| stack.close(key, window, cx))))
                .relative()
                .flex()
                .flex_none()
                .size(px(28.))
                .mt(px(-4.))
                .mr(px(-2.))
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(transparent_black())
                .text_color(muted)
                .cursor_pointer()
                .transition_colors(duration::FAST)
                .press_pace(PRESSED)
                .hover(move |style| style.bg(hover).text_color(foreground))
                .active(|style| style.scale(0.96))
                .child(icon("x", length(16.)))
                .children(ring)
        });
    // It is part of the window, unlike a menu, and has its font.
    let card = popup(cx)
        .font(look(cx).sans.clone())
        .id(ElementId::NamedInteger("toast".into(), shown.as_ref().map_or(0, |shown| shown.1) as u64))
        .relative()
        .w_full()
        .h_full()
        .overflow_hidden()
        .rounded(radius::PANEL)
        .border_1()
        .border_color(border)
        .bg(back)
        .shadow(if front { floating() } else { raised() })
        .transition_colors(duration::STANDARD)
        .transition_no_shadow()
        .fade(now.opacity * fade)
        .child(content);
    let Some((stack, key, focus, ..)) = shown else { return card.into_any_element() };
    let (escape, name) = (stack.clone(), toast.title.clone());
    card.role(if toast.kind == Kind::Error { Role::Alert } else { Role::Status })
        .data("class", "add-project-toasts")
        .aria_label(name)
        .track_focus(&focus.tab_stop(false))
        .occlude()
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                escape.update(cx, |stack, cx| stack.close(key, window, cx));
                cx.stop_propagation();
            }
        })
        // A button that was pressed has stopped it before it gets here.
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
            window.prevent_default();
            stack.update(cx, |stack, _| {
                let origin = stack.aside.get(&key).copied().unwrap_or(0.);
                stack.drag = Some(Drag { key, start: event.position, origin, active: false, samples: Vec::new() });
            });
        })
        .into_any_element()
}

/// A button of a toast: `bordered` its action, plain the one that only closes it.
fn button(id: &'static str, name: SharedString, bordered: bool, focus: Option<&FocusHandle>, window: &Window, cx: &App) -> base::Button {
    let look = look(cx);
    let (strong, hover, foreground) = (look.border_strong, look.surface_muted, look.foreground);
    let ring = focus.filter(|focus| focus_visible(focus, window)).map(|_| focus_ring(px(14.), 1., 1., cx));
    text(base::Button::new(id), 500, 14., 20.)
        .accessibility_label(name)
        .when_some(focus, |button, focus| button.track_focus(focus))
        .relative()
        .flex()
        .flex_none()
        .h(px(28.))
        .items_center()
        .rounded_full()
        .whitespace_nowrap()
        .px(px(10.))
        .cursor_pointer()
        .transition_colors(duration::FAST)
        .press_pace(PRESSED)
        .active(|style| style.scale(0.96))
        .map(|button| {
            if bordered {
                button.border_1().border_color(look.border).bg(look.surface).text_color(foreground).hover(move |style| style.border_color(strong).bg(hover))
            } else {
                button.text_color(look.text_secondary).hover(move |style| style.bg(hover).text_color(foreground))
            }
        })
        .children(ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toast_stays_as_long_as_it_takes_to_read() {
        let time = |toast: Toast| time_for(&toast).map(|time| time.as_millis());
        assert_eq!(time(Toast::success("Saved")), Some(4000));
        assert_eq!(time(Toast::success("a".repeat(60)).description("b".repeat(40))), Some(7300));
        assert_eq!(time(Toast::info("a".repeat(400))), Some(10000));
        assert_eq!(time(Toast::warning("Low disk space")), Some(6000));
        assert_eq!(time(Toast::success("Deleted").action("Undo", |_, _, _| {})), Some(6000));
        assert_eq!(time(Toast::loading("Cloning")), None);
        assert_eq!(time(Toast::error("Failed").action("Retry", |_, _, _| {})), None);
        assert_eq!(time(Toast::loading("Cloning").stays(Stays::For(Duration::from_secs(8)))), Some(8000));
        assert_eq!(time(Toast::info("Star it").stays(Stays::UntilClosed)), None);
    }

    #[test]
    fn tucked_toasts_line_up_behind_the_front_one_and_open_ones_stand_apart() {
        let (tucked, height) = lay_out(&[40., 60., 80., 40.], false);
        assert_eq!(height, 68.);
        assert_eq!(tucked[0], Target { up: 0., scale: 1., height: 40., opacity: 1., content: 1. });
        assert_eq!(tucked[1], Target { up: 14., scale: 0.95, height: 40., opacity: 1., content: 0. });
        assert_eq!((tucked[3].up, tucked[3].opacity), (42., 0.));
        let (open, height) = lay_out(&[40., 60., 80., 40.], true);
        assert_eq!(height, 200.);
        assert_eq!(open.iter().map(|target| target.up).collect::<Vec<_>>(), [0., 50., 120., 210.]);
        assert_eq!(open[2], Target { up: 120., scale: 1., height: 80., opacity: 1., content: 1. });
        assert_eq!(lay_out(&[], true).1, 0.);
    }
}
