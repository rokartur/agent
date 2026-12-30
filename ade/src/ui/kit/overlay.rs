//! What everything that opens over the window is made of: where it stands beside its trigger, which of the open ones a
//! press or Escape closes, and where the keyboard's focus goes back to. In the web `@ui-sdk/core` did this under every
//! control of @rokartur/ui, and the rules are its rules.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gpui_kit::base::motion::{Easing, LinearStop, MotionStatus, Transition, transition, transition_with_status};
use gpui_kit::base::{POPUP_PRIORITY, TOP_PRIORITY, layer_priority};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Context, DispatchPhase, Element, ElementId, Entity, FocusHandle, Global, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, KeyBinding,
    KeyDownEvent, Keystroke, LayoutId, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, NoAction, Pixels, Point, ScrollEvent, Size, Style, Subscription, Task, WeakEntity,
    Window, WindowId, actions, canvas, div, point, px, size,
};

use crate::look::{duration, look};

actions!(overlay, [Close]);

/// The key context of a popover's or dialog's panel. A field in one that wants Escape for itself handles [`Close`].
pub const CONTEXT: &str = "Overlay";

pub fn install(cx: &mut App) {
    cx.set_global(Layers::default());
    // The base's dialog takes Enter as "confirm" before a list in it hears the key; its buttons press themselves.
    cx.bind_keys([KeyBinding::new("escape", Close, Some(CONTEXT)), KeyBinding::new("enter", NoAction {}, Some(CONTEXT))]);
    // A menu has the whole keyboard, whatever the window binds; what opens without taking the focus still hears Escape.
    cx.intercept_keystrokes(|event, window, cx| {
        cx.default_global::<Layers>().answered = false;
        let Some(layer) = open(window, cx).into_iter().rfind(|layer| layer.kind != Kind::Toasts) else { return };
        if matches!(layer.kind, Kind::Menu | Kind::Context) {
            if (layer.key)(&event.keystroke, window, cx) {
                answer(cx);
            }
        } else if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() && !layer.focus.contains_focused(window, cx) {
            (layer.close)(Reason::Escape, window, cx);
            answer(cx);
        }
    })
    .detach();
}

fn answer(cx: &mut App) {
    cx.default_global::<Layers>().answered = true;
    crate::ui::keys::take(cx);
}

/// Whether something open took the key press being dispatched. The engine calls every interceptor of a press, also after
/// one stopped it, so those that come later ask here.
pub fn answered(cx: &App) -> bool {
    cx.try_global::<Layers>().is_some_and(|layers| layers.answered)
}

/// Why something closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Escape,
    /// A press beside it.
    Outside,
    /// Its trigger, a choice in it, or the code that opened it.
    Asked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Has the keyboard and the pointer to itself: a press beside it closes it and does nothing else.
    Menu,
    /// Has the keyboard to itself, but a press beside it closes it and counts where it landed.
    Context,
    /// Leaves the window usable, with the same press.
    Popover,
    /// A popover that only tells about its trigger: it is no reason for another to wait.
    Card,
    Dialog,
    /// Belongs to no layer: a press on it closes nothing.
    Toasts,
}

type CloseLayer = Box<dyn Fn(Reason, &mut Window, &mut App)>;
type LayerKey = Box<dyn Fn(&Keystroke, &mut Window, &mut App) -> bool>;

/// One open thing. It is open for the others for as long as its owner keeps it.
pub(super) struct Layer {
    pub kind: Kind,
    window: WindowId,
    /// Its panels, a menu's submenus after it.
    pub bounds: RefCell<Vec<Bounds<Pixels>>>,
    trigger: Rc<Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
    /// Has the focus once this closes.
    pub returns: Option<FocusHandle>,
    close: CloseLayer,
    key: LayerKey,
}

impl Layer {
    pub fn open(kind: Kind, focus: &FocusHandle, returns: Option<FocusHandle>, close: CloseLayer, window: &Window, cx: &mut App) -> Rc<Layer> {
        Layer::add(kind, Rc::default(), focus, returns, close, Box::new(|_, _, _| false), window, cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn add(kind: Kind, trigger: Rc<Cell<Bounds<Pixels>>>, focus: &FocusHandle, returns: Option<FocusHandle>, close: CloseLayer, key: LayerKey, window: &Window, cx: &mut App) -> Rc<Layer> {
        let layer = Rc::new(Layer { kind, window: window.window_handle().window_id(), bounds: RefCell::default(), trigger, focus: focus.clone(), returns, close, key });
        let layers = &mut cx.default_global::<Layers>().open;
        layers.retain(|layer| layer.strong_count() > 0);
        layers.push(Rc::downgrade(&layer));
        layer
    }

    fn holds(&self, at: Point<Pixels>) -> bool {
        self.bounds.borrow().iter().any(|bounds| bounds.contains(&at)) || matches!(self.kind, Kind::Popover | Kind::Card) && self.trigger.get().contains(&at)
    }
}

#[derive(Default)]
struct Layers {
    /// In the order they opened.
    open: Vec<Weak<Layer>>,
    /// The press under way was answered by the first panel that heard it.
    pressed: bool,
    /// The key press under way was taken by what is open.
    answered: bool,
}

impl Global for Layers {}

fn open(window: &Window, cx: &App) -> Vec<Rc<Layer>> {
    let window = window.window_handle().window_id();
    let layers = cx.try_global::<Layers>().map(|layers| layers.open.iter().filter_map(Weak::upgrade).filter(|layer| layer.window == window).collect());
    layers.unwrap_or_default()
}

/// Whether a menu or popover is open in the window: a hover card waits then.
pub fn any_open(window: &Window, cx: &App) -> bool {
    open(window, cx).iter().any(|layer| matches!(layer.kind, Kind::Menu | Kind::Context | Kind::Popover))
}

/// Whether something is open that a web page would show through: on Windows its view draws above all the window draws.
pub fn under_pages(window: &Window, cx: &App) -> bool {
    cfg!(windows) && (any_open(window, cx) || super::dialog::any_open(window, cx))
}

/// Whether what lost the focus stood in `own` and nothing open will give it back: `own` takes it at once then, or the key
/// that drew this frame reaches nothing.
pub fn lost_in(own: &FocusHandle, window: &Window, cx: &App) -> bool {
    !any_open(window, cx) && window.focus_lost_restore_target(cx).is_some_and(|near| own.contains(&near, window))
}

/// Whether a menu or popover is open that does not hold what is at `at`.
pub(super) fn behind(at: Point<Pixels>, window: &Window, cx: &App) -> bool {
    any_open(window, cx) && !open(window, cx).iter().any(|layer| layer.kind != Kind::Toasts && layer.bounds.borrow().iter().any(|bounds| bounds.contains(&at)))
}

/// Where the focus returns to once what opens now closes. What a menu's row opens returns to the menu's trigger, since
/// the row is gone by then.
pub(super) fn returning(window: &Window, cx: &App) -> Option<FocusHandle> {
    let focused = window.focused(cx)?;
    match open(window, cx).into_iter().rfind(|layer| matches!(layer.kind, Kind::Menu | Kind::Context) && layer.focus.contains(&focused, window)) {
        Some(menu) => menu.returns.clone(),
        None => Some(focused),
    }
}

/// Closes what a press at `at` is outside of, from the top one down to the first that holds it.
fn press(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if std::mem::replace(&mut cx.default_global::<Layers>().pressed, true) {
        return;
    }
    cx.defer(|cx| cx.default_global::<Layers>().pressed = false);
    let layers = open(window, cx);
    if layers.iter().any(|layer| layer.kind == Kind::Toasts && layer.holds(at)) {
        return;
    }
    let (mut closing, mut consumed) = (Vec::new(), false);
    for layer in layers.iter().rev().filter(|layer| layer.kind != Kind::Toasts) {
        if layer.holds(at) {
            break;
        }
        if layer.kind == Kind::Dialog {
            // Alone, a dialog closes when the press on its backdrop is let go, which the backdrop hears itself.
            if !consumed && !closing.is_empty() {
                closing.push(layer);
            }
            break;
        }
        consumed |= layer.kind == Kind::Menu;
        closing.push(layer);
    }
    for layer in closing {
        (layer.close)(Reason::Outside, window, cx);
    }
    if consumed {
        window.prevent_default();
        cx.stop_propagation();
    }
}

/// A panel's paint calls this: whichever is first to hear a press answers for all.
pub(super) fn listen(window: &mut Window) {
    window.on_mouse_event(|event: &MouseDownEvent, phase: DispatchPhase, window, cx| {
        if phase.capture() {
            press(event.position, window, cx);
        }
    });
    // What a context menu was opened on has scrolled away from it.
    window.on_mouse_event(|event: &ScrollEvent, phase: DispatchPhase, window, cx| {
        if phase.capture()
            && let Some(layer) = open(window, cx).pop().filter(|layer| layer.kind == Kind::Context && !layer.holds(event.position))
        {
            (layer.close)(Reason::Outside, window, cx);
        }
    });
}

/// What has the focus when a popup opens.
#[derive(Clone, Default)]
pub enum Initial {
    /// The first control in it, as Tab would find it, or else the panel. A control that took the focus while the popup
    /// was drawn first keeps it.
    #[default]
    First,
    Panel,
    This(FocusHandle),
    /// The focus stays where it is.
    None,
}

impl Initial {
    /// Moves the focus. The panel must have been drawn, since the order of its controls is known only then.
    pub(super) fn take(self, panel: &FocusHandle, window: &mut Window, cx: &mut App) {
        match self {
            Initial::First => {
                if panel.contains_focused(window, cx) && !panel.is_focused(window) {
                    return;
                }
                panel.focus(window, cx);
                window.focus_next(cx);
                if !panel.contains_focused(window, cx) {
                    panel.focus(window, cx);
                }
            }
            Initial::Panel => panel.focus(window, cx),
            Initial::This(handle) => handle.focus(window, cx),
            Initial::None => {}
        }
    }
}

/// What a trigger is built from. Its element must track `focus`, which the keyboard opens the popup from and returns to.
pub struct Trigger {
    pub open: bool,
    pub focus: FocusHandle,
}

pub type Change = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Key = Rc<dyn Fn(&Keystroke, &mut Window, &mut App) -> bool>;

/// Which row a menu starts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Start {
    None,
    First,
    Last,
    /// The one that is on, else the first.
    Chosen,
}

/// Whether a popup is open, and its part among the others. What the popup shows closes it with [`Popup::close`].
pub struct Popup {
    kind: Kind,
    open: bool,
    /// Counts the times it opened.
    pub(super) session: usize,
    pub(super) start: Start,
    controlled: bool,
    change: Option<Change>,
    pub(super) key: Option<Key>,
    pub(super) trigger: FocusHandle,
    pub(super) panel: FocusHandle,
    pub(super) at: Rc<Cell<Bounds<Pixels>>>,
    pub(super) layer: Option<Rc<Layer>>,
    /// Taken by the first frame that shows the panel.
    initial: Option<Initial>,
    wants: Initial,
    /// Has the focus after it closes, when that is not its trigger.
    pub(super) returns: Option<FocusHandle>,
    /// Has no trigger of its own: the focus returns to what had it.
    pub(super) loose: bool,
    /// Where and when the press that opened it began, until it is let go.
    pub(super) pressed: Option<(Point<Pixels>, Instant)>,
    blur: Option<Subscription>,
    /// The pointer resting on its trigger opened it, and leaving closes it.
    pub(super) hovered: bool,
    pub(super) waiting: Option<Task<()>>,
}

impl Popup {
    pub(super) fn of(id: impl Into<ElementId>, kind: Kind, window: &mut Window, cx: &mut App) -> Entity<Popup> {
        window.use_keyed_state(id, cx, |_, cx| Popup::new(kind, cx))
    }

    pub(super) fn new(kind: Kind, cx: &mut Context<Popup>) -> Popup {
        Popup {
            kind,
            open: false,
            session: 0,
            start: Start::None,
            controlled: false,
            change: None,
            key: None,
            trigger: cx.focus_handle(),
            panel: cx.focus_handle(),
            at: Rc::default(),
            layer: None,
            initial: None,
            wants: Initial::default(),
            returns: None,
            loose: false,
            pressed: None,
            blur: None,
            hovered: false,
            waiting: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Takes this frame's props: `open` when the caller decides it.
    pub(super) fn sync(popup: &Entity<Popup>, open: Option<bool>, change: Option<Change>, wants: Initial, window: &mut Window, cx: &mut App) {
        let now = popup.update(cx, |popup, _| {
            (popup.controlled, popup.change, popup.wants) = (open.is_some(), change, wants);
            popup.open
        });
        if let Some(open) = open.filter(|open| *open != now) {
            Popup::turn(popup, open, window, cx);
        }
    }

    pub fn close(popup: &Entity<Popup>, window: &mut Window, cx: &mut App) {
        Popup::ask(popup, false, window, cx);
    }

    pub(super) fn ask(popup: &Entity<Popup>, open: bool, window: &mut Window, cx: &mut App) {
        let this = popup.read(cx);
        if this.open == open {
            return;
        }
        let change = this.change.clone();
        if !this.controlled {
            Popup::turn(popup, open, window, cx);
        }
        if let Some(change) = change {
            change(open, window, cx);
        }
    }

    fn turn(popup: &Entity<Popup>, open: bool, window: &mut Window, cx: &mut App) {
        if !open {
            let this = popup.update(cx, |this, cx| {
                (this.open, this.hovered) = (false, false);
                // Closed before its first frame, it takes no focus in the last one.
                this.initial = None;
                this.blur = None;
                cx.notify();
                (this.layer.take(), this.panel.clone())
            });
            if let (Some(layer), panel) = this {
                give_back(&panel, layer.returns.clone(), window, cx);
            }
            return;
        }
        let this = popup.read(cx);
        let returns = this.returns.clone().or_else(|| if this.loose { returning(window, cx) } else { Some(this.trigger.clone()) });
        let (weak, keys) = (popup.downgrade(), popup.downgrade());
        let this = popup.read(cx);
        let (kind, trigger, panel) = (this.kind, this.at.clone(), this.panel.clone());
        let close = Box::new(move |_, window: &mut Window, cx: &mut App| {
            if let Some(popup) = weak.upgrade() {
                Popup::ask(&popup, false, window, cx);
            }
        });
        let key = Box::new(move |stroke: &Keystroke, window: &mut Window, cx: &mut App| {
            let key = keys.upgrade().and_then(|popup| popup.read(cx).key.clone());
            key.is_some_and(|key| key(stroke, window, cx))
        });
        let layer = Layer::add(kind, trigger, &panel, returns, close, key, window, cx);
        popup.update(cx, |this, cx| {
            this.open = true;
            this.session += 1;
            this.layer = Some(layer);
            this.waiting = None;
            // A menu that starts on a row gives it the focus itself.
            let row = kind == Kind::Menu && this.start != Start::None;
            this.initial = Some(if this.hovered || row { Initial::None } else { this.wants.clone() });
            this.blur = matches!(kind, Kind::Menu | Kind::Card).then(|| {
                cx.observe_window_activation(window, |_, window, cx| {
                    if !window.is_window_active() {
                        let popup = cx.entity();
                        window.defer(cx, move |window, cx| Popup::ask(&popup, false, window, cx));
                    }
                })
            });
            cx.notify();
        });
    }
}

/// The focus goes back from a closing `panel`, unless it has already moved on. It goes at once: a frame without the panel
/// and with its focus would count as focus lost, which a page answers by taking the focus itself. What closed the panel can
/// still move it on after this.
pub(super) fn give_back(panel: &FocusHandle, returns: Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    if !panel.contains_focused(window, cx) {
        return;
    }
    match returns {
        Some(returns) => returns.focus(window, cx),
        None => window.blur(cx),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    #[default]
    Bottom,
    Left,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// Where a panel stands: beside its trigger, or with its corner at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub side: Side,
    pub align: Align,
    pub offset: f32,
    pub align_offset: f32,
    /// How far it keeps from the window's edges.
    pub padding: f32,
    /// At the corner of its anchor, moved off the edges instead of turned to the other side.
    pub corner: bool,
}

impl Place {
    fn point(&self, anchor: Bounds<Pixels>, panel: Size<Pixels>, side: Side) -> Point<Pixels> {
        let (offset, along) = (px(self.offset), px(self.align_offset));
        let x = match self.align {
            Align::Start => anchor.left() + along,
            Align::Center => anchor.center().x - panel.width / 2. + along,
            Align::End => anchor.right() - panel.width - along,
        };
        let y = match self.align {
            Align::Start => anchor.top() + along,
            Align::Center => anchor.center().y - panel.height / 2. + along,
            Align::End => anchor.bottom() - panel.height - along,
        };
        match side {
            Side::Top => point(x, anchor.top() - panel.height - offset),
            Side::Bottom => point(x, anchor.bottom() + offset),
            Side::Left => point(anchor.left() - panel.width - offset, y),
            Side::Right => point(anchor.right() + offset, y),
        }
    }

    /// How far a panel at `at` reaches past the window's edge on its side.
    fn over(&self, at: Point<Pixels>, panel: Size<Pixels>, window: Size<Pixels>, side: Side) -> Pixels {
        let padding = px(self.padding);
        match side {
            Side::Top => padding - at.y,
            Side::Bottom => at.y + panel.height - (window.height - padding),
            Side::Left => padding - at.x,
            Side::Right => at.x + panel.width - (window.width - padding),
        }
    }

    /// The most a panel can take on `side`.
    fn room(&self, anchor: Bounds<Pixels>, window: Size<Pixels>, side: Side) -> Size<Pixels> {
        let (offset, padding) = (px(self.offset), px(self.padding));
        let mut room = size(window.width - padding * 2., window.height - padding * 2.);
        if !self.corner {
            match side {
                Side::Top => room.height = anchor.top() - offset - padding,
                Side::Bottom => room.height = window.height - padding - anchor.bottom() - offset,
                Side::Left => room.width = anchor.left() - offset - padding,
                Side::Right => room.width = window.width - padding - anchor.right() - offset,
            }
        }
        size(room.width.max(px(0.)), room.height.max(px(0.)))
    }

    /// `computePlacement`: the wanted side, or the other one where less of the panel would be past the edge; then along
    /// the trigger, inside the window but never off the trigger.
    fn find(&self, anchor: Bounds<Pixels>, panel: Size<Pixels>, window: Size<Pixels>) -> (Point<Pixels>, Side) {
        let padding = px(self.padding);
        let clamp = |value: Pixels, low: Pixels, high: Pixels| value.max(low).min(low.max(high));
        if self.corner {
            let x = clamp(anchor.left(), padding, window.width - panel.width - padding);
            return (point(x, clamp(anchor.top(), padding, window.height - panel.height - padding)), Side::Bottom);
        }
        let (mut side, mut at) = (self.side, self.point(anchor, panel, self.side));
        let over = self.over(at, panel, window, side);
        if over > px(0.) {
            let other = match side {
                Side::Top => Side::Bottom,
                Side::Bottom => Side::Top,
                Side::Left => Side::Right,
                Side::Right => Side::Left,
            };
            let turned = self.point(anchor, panel, other);
            if self.over(turned, panel, window, other) < over {
                (side, at) = (other, turned);
            }
        }
        if matches!(side, Side::Top | Side::Bottom) {
            let x = clamp(at.x, padding, window.width - panel.width - padding);
            at.x = if x == at.x { x } else { clamp(x, anchor.left() - panel.width, anchor.right()) };
        } else {
            let y = clamp(at.y, padding, window.height - panel.height - padding);
            at.y = if y == at.y { y } else { clamp(y, anchor.top() - panel.height, anchor.bottom()) };
        }
        (at, side)
    }
}

thread_local! {
    /// The priority of the panel being laid out, so that what opens from it is drawn over it.
    static PRIORITY: Cell<usize> = const { Cell::new(0) };
}

type Panel = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> AnyElement>;

/// The panel of a popup, over the window and beside its anchor. It is laid out once the anchor's place is known, so it
/// follows a trigger that moves within the same frame.
pub(super) struct Floating {
    pub at: Rc<Cell<Bounds<Pixels>>>,
    pub place: Place,
    pub popup: Entity<Popup>,
    /// A menu's submenu is one deeper than what it opens from.
    pub depth: usize,
    /// How far it still is from its place, towards the trigger, and how large out of it.
    pub shift: f32,
    pub scale: f32,
    /// A submenu on its way out no longer counts as part of its menu.
    pub leaves: bool,
    /// Builds the panel for an anchor of these bounds.
    pub build: Option<Panel>,
}

impl Floating {
    pub fn priority() -> usize {
        layer_priority(POPUP_PRIORITY).max(PRIORITY.get() + 1)
    }

    /// Draws it after the rest of the window.
    pub fn draw(self, window: &mut Window, cx: &mut App) {
        self.draw_at(Floating::priority(), window, cx);
    }

    /// As an element that draws it over every dialog.
    pub fn over_dialogs(self) -> impl IntoElement {
        canvas(move |_, window, cx| self.draw_at(TOP_PRIORITY - 100, window, cx), |_, _, _, _| {}).absolute().size_0()
    }

    fn draw_at(self, priority: usize, window: &mut Window, cx: &mut App) {
        let mut element = super::neutral::inherit(Deferred { floating: self, priority }.into_any_element());
        element.layout_as_root(size(AvailableSpace::MinContent, AvailableSpace::MinContent), window, cx);
        window.defer_draw(element, Point::default(), priority, None);
    }
}

struct Deferred {
    floating: Floating,
    priority: usize,
}

impl Element for Deferred {
    type RequestLayoutState = ();
    type PrepaintState = Option<(AnyElement, Point<Pixels>, Point<Pixels>)>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (window.request_layout(Style::default(), None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Self::PrepaintState {
        let floating = &mut self.floating;
        let before = PRIORITY.replace(self.priority);
        let (place, anchor, viewport) = (floating.place, floating.at.get(), window.viewport_size());
        let panel = floating.build.take()?(anchor, window, cx);
        // As large as it wants to be, then no larger than the room on the side it ended up on.
        let mut panel = div().flex().flex_col().max_w_full().max_h_full().child(panel).into_any_element();
        let grown = floating.scale;
        let fit = |panel: &mut AnyElement, room: Size<Pixels>, window: &mut Window, cx: &mut App| {
            window.with_element_scale(grown, None, |window| panel.layout_as_root(room.map(AvailableSpace::Definite), window, cx))
        };
        let whole = Place { corner: true, ..place }.room(anchor, viewport, place.side);
        let mut taken = fit(&mut panel, whole, window, cx);
        let (mut at, side) = place.find(anchor, taken, viewport);
        let room = place.room(anchor, viewport, side);
        if taken.width > room.width || taken.height > room.height {
            taken = fit(&mut panel, room, window, cx);
            at = Place { side, ..place }.find(anchor, taken, viewport).0;
        }
        let scale = window.scale_factor();
        let snap = |value: Pixels| px((f32::from(value) * scale).round() / scale);
        let at = point(snap(at.x), snap(at.y));
        let popup = floating.popup.read(cx);
        if let Some(layer) = popup.layer.clone().filter(|_| !floating.leaves) {
            let bounds = Bounds::new(at, taken);
            let mut panels = layer.bounds.borrow_mut();
            panels.truncate(floating.depth);
            panels.push(bounds);
            window.insert_hitbox(bounds, HitboxBehavior::BlockMouse);
        }
        let shift = px(floating.shift);
        let shift = match side {
            Side::Top => point(px(0.), shift),
            Side::Bottom => point(px(0.), -shift),
            Side::Left => point(shift, px(0.)),
            Side::Right => point(-shift, px(0.)),
        };
        // The web's `--transform-origin`: where the panel is aligned to the trigger, on the edge the panel stands at, a
        // whole number of pixels from the panel's corner.
        let along = |low: Pixels, high: Pixels| match place.align {
            Align::Start => low,
            Align::Center => (low + high) / 2.,
            Align::End => high,
        };
        let origin = match side {
            Side::Top => point(along(anchor.left(), anchor.right()), anchor.top()),
            Side::Bottom => point(along(anchor.left(), anchor.right()), anchor.bottom()),
            Side::Left => point(anchor.left(), along(anchor.top(), anchor.bottom())),
            Side::Right => point(anchor.right(), along(anchor.top(), anchor.bottom())),
        };
        let origin = at + point((origin.x - at.x).round(), (origin.y - at.y).round());
        window.with_element_pose(grown, shift, Some(origin), |window| panel.prepaint_at(at, window, cx));
        PRIORITY.set(before);
        Some((panel, origin, shift))
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), panel: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        let popup = &self.floating.popup;
        if popup.read(cx).open {
            listen(window);
        }
        if let Some((panel, origin, shift)) = panel {
            window.with_element_pose(self.floating.scale, *shift, Some(*origin), |window| panel.paint(window, cx));
        }
        let (initial, session) = popup.update(cx, |popup, _| (popup.initial.take(), popup.session));
        if let Some(initial) = initial {
            let popup = popup.clone();
            window.defer(cx, move |window, cx| {
                // Closed in the meantime, it would take the focus from what closed it.
                let shown = popup.read(cx);
                if shown.open && shown.session == session {
                    let panel = shown.panel.clone();
                    initial.take(&panel, window, cx);
                }
            });
        }
    }
}

/// How a trigger opens its popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Opens {
    /// As the button goes down, like a native menu.
    Press,
    Click,
    /// It opens itself.
    Never,
}

thread_local! {
    static UNDER_OPEN: Cell<bool> = const { Cell::new(false) };
}

/// What is laid out now is the trigger of a panel that is open: its tooltip stays away, for the panel says more.
pub(super) fn under_open() -> bool {
    UNDER_OPEN.get()
}

pub(super) struct Anchored {
    /// What the child's own ids are under, so two triggers built alike share neither hover nor tooltip.
    pub id: Option<ElementId>,
    pub child: AnyElement,
    pub popup: Entity<Popup>,
    pub opens: Opens,
    /// Where the child's bounds go.
    pub at: Rc<Cell<Bounds<Pixels>>>,
    pub floating: Option<Floating>,
    /// Hears the pointer.
    pub over: Option<Over>,
}

/// What the pointer does about a trigger, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pointer {
    /// It moved, over the trigger or elsewhere.
    Inside,
    Outside,
    Click,
}

pub(super) type Over = Rc<dyn Fn(Pointer, Point<Pixels>, &mut Window, &mut App)>;

impl Element for Anchored {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        self.id.clone()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        // Components render as their layout is asked for.
        let before = UNDER_OPEN.replace(self.opens != Opens::Never && self.popup.read(cx).is_open());
        let layout = self.child.request_layout(window, cx);
        UNDER_OPEN.set(before);
        (layout, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Option<Hitbox> {
        self.at.set(bounds);
        let hitbox = (self.opens != Opens::Never || self.over.is_some()).then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal));
        self.child.prepaint(window, cx);
        if let Some(floating) = self.floating.take() {
            floating.draw(window, cx);
        }
        hitbox
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), hitbox: &mut Option<Hitbox>, window: &mut Window, cx: &mut App) {
        if let Some(hitbox) = hitbox.take() {
            if let Some(over) = self.over.take() {
                hear(over, hitbox.clone(), window);
            }
            if self.opens != Opens::Never {
                opener(self.popup.downgrade(), self.opens, hitbox, window);
            }
        }
        self.child.paint(window, cx);
    }
}

fn hear(over: Over, hitbox: Hitbox, window: &mut Window) {
    window.on_mouse_event({
        let (over, hitbox) = (over.clone(), hitbox.clone());
        move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.capture() {
                over(if hitbox.is_hovered(window) { Pointer::Inside } else { Pointer::Outside }, event.position, window, cx);
            }
        }
    });
    window.on_mouse_event({
        let over = over.clone();
        move |event: &MouseExitEvent, phase, window, cx| {
            if phase.capture() {
                over(Pointer::Outside, event.position, window, cx);
            }
        }
    });
    // In the bubbling phase, so that a child can keep its click to itself.
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
            over(Pointer::Click, event.position, window, cx);
        }
    });
}

/// A press this long that has moved this far chooses the row it is let go on.
const HELD: Duration = Duration::from_millis(200);
const DRAGGED: f64 = 4.;

/// Whether letting go at `at` ends a press that was held and dragged there, rather than a click.
pub(super) fn dragged(pressed: (Point<Pixels>, Instant), at: Point<Pixels>) -> bool {
    pressed.1.elapsed() >= HELD && (at - pressed.0).magnitude() > DRAGGED
}

fn opener(popup: WeakEntity<Popup>, opens: Opens, hitbox: Hitbox, window: &mut Window) {
    let start = move |popup: &Entity<Popup>, start: Start, cx: &mut App| popup.update(cx, |popup, _| popup.start = start);
    window.on_mouse_event({
        let (popup, hitbox) = (popup.clone(), hitbox.clone());
        move |event: &MouseDownEvent, phase, window, cx| {
            let Some(popup) = popup.upgrade().filter(|_| phase.capture() && event.button == MouseButton::Left && hitbox.is_hovered(window)) else { return };
            popup.update(cx, |popup, _| popup.pressed = Some((event.position, Instant::now())));
            if opens == Opens::Press && !popup.read(cx).open {
                start(&popup, Start::None, cx);
                Popup::ask(&popup, true, window, cx);
            }
        }
    });
    window.on_mouse_event({
        let popup = popup.clone();
        move |event: &MouseUpEvent, phase, window, cx| {
            let Some(popup) = popup.upgrade().filter(|_| phase.capture() && event.button == MouseButton::Left) else { return };
            let this = popup.read(cx);
            let Some(pressed) = this.pressed else { return };
            let open = this.open;
            let inside = this.layer.as_ref().is_some_and(|layer| layer.bounds.borrow().iter().any(|bounds| bounds.contains(&event.position)));
            if opens == Opens::Click {
                if hitbox.is_hovered(window) {
                    // A click on the trigger of one that the pointer opened keeps it.
                    let kept = popup.update(cx, |popup, _| std::mem::take(&mut popup.hovered));
                    Popup::ask(&popup, kept || !open, window, cx);
                }
            } else if open && !inside && !hitbox.bounds.contains(&event.position) && dragged(pressed, event.position) {
                Popup::ask(&popup, false, window, cx);
            }
            // The row under the pointer still asks how the press began.
            cx.defer(move |cx| popup.update(cx, |popup, _| popup.pressed = None));
        }
    });
    window.on_key_event(move |event: &KeyDownEvent, phase, window, cx| {
        // The key that closed a menu gave the trigger its focus back, and must not open it again.
        let Some(popup) = popup.upgrade().filter(|popup| phase.capture() && !answered(cx) && popup.read(cx).trigger.is_focused(window)) else { return };
        if event.keystroke.modifiers.modified() {
            return;
        }
        let open = popup.read(cx).open;
        let row = match event.keystroke.key.as_str() {
            "enter" | "space" => Start::First,
            "down" if opens == Opens::Press => Start::First,
            "up" if opens == Opens::Press => Start::Last,
            _ => return,
        };
        start(&popup, row, cx);
        Popup::ask(&popup, !open, window, cx);
        cx.stop_propagation();
    });
}

/// `--ease-spring`: a spring that only settles, as the web's stylesheet wrote it down.
const SPRING: [f32; 37] = [
    0., 0.0213, 0.0739, 0.1443, 0.2235, 0.305, 0.3849, 0.4606, 0.5305, 0.594, 0.6508, 0.7011, 0.7452, 0.7836, 0.8168, 0.8454, 0.8699, 0.8907, 0.9084, 0.9234, 0.9361, 0.9467, 0.9557, 0.9632, 0.9694,
    0.9747, 0.979, 0.9826, 0.9857, 0.9882, 0.9902, 0.992, 0.9934, 0.9946, 0.9955, 0.9963, 1.,
];

pub(super) fn ease_spring() -> Easing {
    Easing::linear_stops(SPRING.map(|output| LinearStop { input: None, output })).expect("the stops are in order")
}

pub(super) fn ease_enter() -> Easing {
    Easing::cubic_bezier(0.23, 1., 0.32, 1.).expect("the curve is one")
}

pub fn ease_standard() -> Easing {
    Easing::cubic_bezier(0.2, 0., 0., 1.).expect("the curve is one")
}

/// Whether something shown for the first time is on its way in. The page draws the start of such a movement for one frame
/// and lets it begin with the next: it takes `data-starting-style` away only once a frame has shown it.
fn begun(id: ElementId, shown: bool, still: bool, window: &mut Window, cx: &mut App) -> bool {
    /// When its first frame was drawn, then whether another was.
    #[derive(Clone, Copy, PartialEq)]
    enum Shown {
        Not,
        Since(Instant),
        Begun,
    }
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(id, cx, |_, _| if still { Shown::Begun } else { Shown::Not });
    let was = *state.read(cx);
    let next = match was {
        _ if !shown => Shown::Not,
        Shown::Not if look(cx).reduced_motion => Shown::Begun,
        Shown::Not => Shown::Since(now),
        Shown::Since(first) if now > first => Shown::Begun,
        was => was,
    };
    if next != was {
        state.update(cx, |state, _| *state = next);
    }
    if matches!(next, Shown::Since(_)) {
        window.request_animation_frame();
    }
    next == Shown::Begun
}

/// How far something shown for the first time has come in, from 0 to 1. What is `still` is there at once.
pub fn arrive(id: ElementId, still: bool, motion: Transition, window: &mut Window, cx: &mut App) -> f32 {
    let begun = begun(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "begun".into()), true, still, window, cx);
    transition(id, if begun { 1. } else { 0. }, motion, window, cx)
}

/// `--duration-spring`.
pub(super) const GROW: Duration = Duration::from_millis(180);

/// How a panel comes and goes: it fades, slides from and towards its trigger, and grows out of it and back.
#[derive(Clone, Copy)]
pub(super) struct Motion {
    pub enter: Duration,
    pub exit: Duration,
    pub slide: Duration,
    /// How far off it starts and ends.
    pub from: f32,
    pub to: f32,
    /// How long it grows, and its scale as it starts and ends.
    pub grow: Duration,
    pub small: f32,
    pub shrunk: f32,
}

/// Where a panel is on its way in or out.
#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub opacity: f32,
    /// How far off its place it is.
    pub shift: f32,
    pub scale: f32,
}

impl Motion {
    pub const POPOVER: Motion = Motion { enter: duration::FAST, exit: duration::FAST, slide: duration::CONSIDERED, from: 5., to: 2.5, grow: GROW, small: 0.97, shrunk: 0.98 };

    /// The page's `popup` class, of its menus too.
    pub const POPUP: Motion =
        Motion { enter: Duration::from_millis(87), exit: Duration::from_micros(101_500), slide: Duration::ZERO, from: 0., to: 0., grow: duration::STANDARD, small: 0.96, shrunk: 0.96 };

    /// How it stands now, or none when nothing is left to draw.
    pub fn sample(self, id: &ElementId, open: bool, window: &mut Window, cx: &mut App) -> Option<Pose> {
        self.sample_along(ease_enter(), ease_spring(), id, open, window, cx)
    }

    /// The page's `popup`: all of it along the spring, and out along `--ease-exit`.
    pub fn sample_popup(self, id: &ElementId, open: bool, window: &mut Window, cx: &mut App) -> Option<Pose> {
        self.sample_from(true, ease_spring(), ease_spring(), super::motion::easing(super::motion::EXIT), id, open, window, cx)
    }

    /// [`Motion::sample`] of what comes into view along `enter`, and into its place along `moves`.
    pub fn sample_along(self, enter: Easing, moves: Easing, id: &ElementId, open: bool, window: &mut Window, cx: &mut App) -> Option<Pose> {
        self.sample_from(true, enter, moves, ease_standard(), id, open, window, cx)
    }

    /// Of a page over its window: in and out along `ease-out`.
    pub fn sample_out(self, id: &ElementId, open: bool, window: &mut Window, cx: &mut App) -> Option<Pose> {
        let curve = || super::motion::easing(super::motion::EASE_OUT);
        self.sample_from(true, curve(), curve(), curve(), id, open, window, cx)
    }

    /// Of what `motion` moves in the page: on `spring.snappy`, and from the frame it comes in.
    pub fn sample_sprung(self, id: &ElementId, open: bool, window: &mut Window, cx: &mut App) -> Option<Pose> {
        self.sample_from(false, ease_enter(), super::motion::snappy_curve(), ease_standard(), id, open, window, cx)
    }

    /// With `later` it begins a frame after the first.
    #[allow(clippy::too_many_arguments)]
    fn sample_from(self, later: bool, enter: Easing, moves: Easing, leaves: Easing, id: &ElementId, open: bool, window: &mut Window, cx: &mut App) -> Option<Pose> {
        let part = |name: &str| ElementId::NamedChild(std::sync::Arc::new(id.clone()), name.to_string().into());
        // Where it starts from is written anew each time it opens: a panel that opens again on its way out goes on from
        // where it is.
        let gone = window.use_keyed_state(part("gone"), cx, |_, _| true);
        if *gone.read(cx) && !open {
            return None;
        }
        let first = *gone.read(cx);
        let begun = begun(part("begun"), open, false, window, cx) || open && !later;
        let ways = [(part("fade"), 0., 1., 0., self.enter, enter), (part("slide"), self.from, 0., self.to, self.slide, moves.clone()), (part("grow"), self.small, 1., self.shrunk, self.grow, moves)];
        let mut moving = false;
        let [opacity, shift, scale] = ways.map(|(id, start, there, end, lasts, curve)| {
            let motion = match (open, begun) {
                (true, true) => Transition::new(lasts).easing(curve),
                // The start is there at once, whatever was drawn before.
                (true, false) if first => Transition::new(Duration::ZERO),
                (true, false) => Transition::new(lasts).easing(curve),
                (false, _) => Transition::new(self.exit).easing(leaves.clone()),
            };
            if first && !later {
                transition_with_status(id.clone(), start, Transition::new(Duration::ZERO), window, cx);
            }
            let to = if !open {
                end
            } else if begun {
                there
            } else {
                start
            };
            let at = transition_with_status(id, to, motion, window, cx);
            moving |= matches!(at.status, MotionStatus::Running | MotionStatus::Delayed);
            at.value
        });
        // One that closes before anything of it was seen has nothing to leave with.
        let left = !open && (!moving || opacity <= 0.);
        if *gone.read(cx) != left {
            gone.update(cx, |gone, _| *gone = left);
        }
        (!left).then_some(Pose { opacity: opacity.clamp(0., 1.), shift, scale })
    }
}

#[cfg(test)]
mod tests;
