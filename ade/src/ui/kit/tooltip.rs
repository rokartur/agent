//! `@rokartur/ui/tooltip`: what a control does, in words over it once the pointer rests there or the keyboard gets there.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{ElementExt as _, Placement, Positioner, TOP_PRIORITY, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, DefiniteLength, FocusHandle, Global, HoverListenerMode, Length, MouseButton, Pixels, Point, Role, SharedString, StyleRefinement, Subscription, Task, WeakEntity, Window,
    deferred, div, point, px,
};

use super::kbd::Kbd;
use super::label::{self, Label};
use super::motion;
use super::overlay::{Motion, Pose};
use crate::look::{duration, look, mix, radius, raised, text};
use crate::ui::keys;

const REST: Duration = Duration::from_millis(340);
/// The pointer may cross to the tooltip in this time.
const LEAVE: Duration = Duration::from_millis(100);
/// The next one opens at once for this long after another closed.
const WARM: Duration = Duration::from_millis(400);
const WIDEST: f32 = 240.;
/// The padding and the border at both sides.
const AROUND: f32 = 26.;
/// The room for a shortcut beside the text.
const CAPS: f32 = 110.;

/// Shows `text` over `element` once the pointer rests on it. The element must be able to hold a child, which finds its place.
pub fn tip<E: StatefulInteractiveElement + ParentElement + Styled>(element: E, text: SharedString) -> E {
    Tooltip::text(text).on(element)
}

/// The `title` of an element on the web: the pointer goes through its text to what is under it, and only the pointer brings
/// it, never the focus.
pub fn title<E: StatefulInteractiveElement + ParentElement + Styled>(element: E, text: SharedString) -> E {
    keyed_title(element, text, None)
}

/// The same with the key that does it.
pub fn keyed_title<E: StatefulInteractiveElement + ParentElement + Styled>(element: E, text: SharedString, keys: Option<&'static str>) -> E {
    Tooltip::text(text.clone()).keys(keys.map(|keys| Keys::Pressed(keys.into()))).through().on(element.data("title", text))
}

type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

#[derive(Clone)]
enum Content {
    Text(SharedString),
    Rich(Draw),
}

/// The shortcut that does what the control does.
#[derive(Clone, Debug, PartialEq)]
pub enum Keys {
    /// The key a command has now, under the user's `keybindings.json`. One without a key shows none.
    Command(SharedString),
    /// A key the view itself hears, as [`Kbd::new`] reads it: "escape", "mod+z".
    Pressed(SharedString),
}

impl Keys {
    fn caps(self, cx: &App) -> Option<Kbd> {
        match self {
            Keys::Command(command) => Some(keys::signs(&command, cx)).filter(|signs| !signs.is_empty()).map(Kbd::signs),
            Keys::Pressed(keys) => Some(Kbd::new(&keys)),
        }
    }
}

/// A tooltip with more than a text, on another side, or for the keyboard too. What the web wrote in its `className` is
/// written over it with the style methods.
#[derive(Clone, IntoElement)]
pub struct Tooltip {
    content: Content,
    keys: Option<Keys>,
    side: Placement,
    anywhere: bool,
    focus: Option<FocusHandle>,
    through: bool,
    style: StyleRefinement,
    /// The border of what it is on, which its child is inside of.
    border: Pixels,
}

impl Tooltip {
    pub fn text(text: impl Into<SharedString>) -> Tooltip {
        Tooltip::with(Content::Text(text.into()))
    }

    /// Its content is made while it shows.
    pub fn rich<E: IntoElement>(content: impl Fn(&mut Window, &mut App) -> E + 'static) -> Tooltip {
        Tooltip::with(Content::Rich(Rc::new(move |window, cx| content(window, cx).into_any_element())))
    }

    fn with(content: Content) -> Tooltip {
        Tooltip { content, keys: None, side: Placement::Top, anywhere: false, focus: None, through: false, style: StyleRefinement::default(), border: px(0.) }
    }

    /// The caps of a shortcut after its text.
    pub fn keys(mut self, keys: impl Into<Option<Keys>>) -> Tooltip {
        self.keys = keys.into();
        self
    }

    /// A line of its text may end between any two characters, for a path.
    pub fn break_all(mut self) -> Tooltip {
        self.anywhere = true;
        self
    }

    pub fn side(mut self, side: Placement) -> Tooltip {
        self.side = side;
        self
    }

    /// The focus of what it is on: it shows when the keyboard gets there.
    pub fn focus(mut self, focus: &FocusHandle) -> Tooltip {
        self.focus = Some(focus.clone());
        self
    }

    /// The pointer goes through it: what lies under it stays in reach.
    pub fn through(mut self) -> Tooltip {
        self.through = true;
        self
    }

    /// Puts it on `element`, after its style is set.
    pub fn on<E: StatefulInteractiveElement + ParentElement + Styled>(mut self, mut element: E) -> E {
        let border = element.style().border_widths.top;
        self.border = border.map_or(px(0.), |border| border.to_pixels(px(16.)));
        element.child(self)
    }
}

impl Styled for Tooltip {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The one that is open, and when the last one closed.
#[derive(Default)]
struct Warm {
    open: Option<WeakEntity<State>>,
    closed: Option<Instant>,
}

impl Global for Warm {}

/// The key that was pressed last.
#[derive(Default)]
struct LastKey(String);

impl Global for LastKey {}

/// Whether the focus that has just come was given back by a menu, a popover or a dialog that a key closed. The web keeps
/// the tooltip away then: no key took the person to the control, it is only where they were before.
fn given_back(window: &Window, cx: &App) -> bool {
    let moves = |key: &str| matches!(key, "tab" | "left" | "right" | "up" | "down" | "home" | "end");
    window.last_input_was_keyboard() && cx.try_global::<LastKey>().is_some_and(|last| !last.0.is_empty() && !moves(&last.0))
}

#[derive(Default)]
struct State {
    bounds: Bounds<Pixels>,
    /// How far the popup goes from where the kit puts it.
    off: Point<Pixels>,
    /// Where the pointer is.
    over: bool,
    over_popup: bool,
    pressed: bool,
    focused: bool,
    open: bool,
    by_focus: bool,
    /// The panel of what it is on is open, so it stays away.
    away: bool,
    /// Another one was there, so this one is there without coming.
    instant: bool,
    waiting: Option<Task<()>>,
    escape: Option<Subscription>,
}

impl State {
    fn show(&mut self, by_focus: bool, cx: &mut Context<State>) {
        self.waiting = None;
        if self.open || self.away {
            return;
        }
        let now = cx.background_executor().now();
        let me = cx.weak_entity();
        let warm = std::mem::replace(cx.default_global::<Warm>(), Warm { open: Some(me.clone()), closed: None });
        let other = warm.open.and_then(|other| other.upgrade());
        self.instant = other.is_some() || warm.closed.is_some_and(|at| now.saturating_duration_since(at) < WARM);
        if let Some(other) = other {
            other.update(cx, |other, cx| other.turn(false, cx));
        }
        self.by_focus = by_focus;
        self.escape = Some(cx.observe_keystrokes(|state, event, _, cx| {
            if event.keystroke.key == "escape" {
                state.hide(cx);
            }
        }));
        self.turn(true, cx);
    }

    fn turn(&mut self, open: bool, cx: &mut Context<State>) {
        self.open = open;
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<State>) {
        self.waiting = None;
        self.escape = None;
        if self.open {
            let closed = Some(cx.background_executor().now());
            *cx.default_global::<Warm>() = Warm { open: None, closed };
            self.turn(false, cx);
        }
    }

    /// Opens or closes it after the pointer came or left.
    fn moved(&mut self, cx: &mut Context<State>) {
        let over = self.over || self.over_popup;
        if over == self.open || over && self.pressed || !over && self.by_focus {
            self.waiting = None;
            return;
        }
        let now = cx.background_executor().now();
        let warm = cx.default_global::<Warm>();
        let warm = warm.open.as_ref().is_some_and(|open| open.upgrade().is_some()) || warm.closed.is_some_and(|at| now.saturating_duration_since(at) < WARM);
        let wait = if !over {
            LEAVE
        } else if warm {
            Duration::ZERO
        } else {
            REST
        };
        if wait.is_zero() {
            return self.show(false, cx);
        }
        self.waiting = Some(cx.spawn(async move |state, cx| {
            cx.background_executor().timer(wait).await;
            let _ = state.update(cx, |state, cx| if over { state.show(false, cx) } else { state.hide(cx) });
        }));
    }
}

const COMES: Motion = Motion { enter: duration::EXIT, exit: duration::INSTANT, slide: duration::EXIT, from: 3., to: 0., grow: duration::EXIT, small: 0.98, shrunk: 0.98 };
/// Another one was there before it. It leaves at once as well.
const THERE: Motion = Motion { enter: Duration::ZERO, exit: Duration::ZERO, slide: Duration::ZERO, from: 0., grow: Duration::ZERO, small: 1., ..COMES };

impl RenderOnce for Tooltip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state("tooltip", cx, |_, _| State::default());
        if !cx.has_global::<LastKey>() {
            cx.set_global(LastKey::default());
            cx.intercept_keystrokes(|event, _, cx| cx.global_mut::<LastKey>().0.clone_from(&event.keystroke.key)).detach();
        }
        let away = super::overlay::under_open();
        if away != state.read(cx).away {
            state.update(cx, |state, cx| {
                state.away = away;
                if away {
                    state.hide(cx);
                }
            });
        }
        // It comes with the focus the keyboard or the program gave, not with the one of a press.
        let focused = self.focus.as_ref().is_some_and(|focus| focus.is_focused(window));
        if focused != state.read(cx).focused {
            let given_back = given_back(window, cx);
            state.update(cx, |state, cx| {
                state.focused = focused;
                if focused && !state.pressed && !given_back {
                    state.show(true, cx);
                } else if !focused && state.by_focus {
                    state.hide(cx);
                }
            });
        }
        let motion = if state.read(cx).instant { THERE } else { COMES };
        let pose = motion.sample_along(motion::spring_curve(), motion::spring_curve(), &"tooltip pose".into(), state.read(cx).open, window, cx);
        let (bounds, off) = (state.read(cx).bounds, state.read(cx).off);
        let (side, anywhere, through) = (self.side, self.anywhere, self.through);
        let title = if let Content::Text(words) = &self.content { Some(words.clone()) } else { None };
        let popup = pose.map(|Pose { opacity, shift, scale }| {
            let words = if let Content::Text(words) = &self.content { Some(words.clone()) } else { None };
            let caps = self.keys.and_then(|keys| keys.caps(cx));
            let keyed = caps.is_some();
            let content = match self.content {
                Content::Text(words) => {
                    let mut font = look(cx).popup.clone();
                    if let Some(family) = &self.style.text.font_family {
                        font.family = family.clone();
                    }
                    let most = match self.style.max_size.width {
                        Some(Length::Definite(DefiniteLength::Absolute(most))) => most.to_pixels(window.rem_size()).into(),
                        _ => WIDEST,
                    };
                    let style = label::styled(window, font, 400, 12., look(cx).background);
                    let width = f32::from(label::width(words.clone(), 0., &style, window)).ceil().min(most - AROUND);
                    let width = motion::spring("tooltip width", width, motion::MORPH, window, cx);
                    motion::crossfade("tooltip text", &words, 12., motion::Leaves { lasts: duration::INSTANT, ..motion::LEAVES }, |words| Label::new(words).anywhere(anywhere), window, cx)
                        .w(px(width))
                        .into_any_element()
                }
                Content::Rich(content) => content(window, cx),
            };
            let look = look(cx);
            let mut popup = text(crate::ui::popup(cx), 400, 12., 16.)
                .id("tooltip popup")
                .role(Role::Tooltip)
                .max_w(px(if keyed { WIDEST + CAPS } else { WIDEST }))
                .px(px(12.))
                .when(keyed, |popup| popup.pr(px(6.)))
                .py(px(6.))
                .rounded(radius::CONTROL)
                .border_1()
                .border_color(mix(look.background, 0.14, look.foreground))
                .bg(look.foreground)
                .text_color(look.background)
                .text_left()
                .whitespace_normal()
                .shadow(raised());
            popup.style().refine(&self.style);
            let (over, placed, seen) = (state.clone(), Rc::new(Cell::new(Point::default())), state.clone());
            let place = placed.clone();
            let down = if side == Placement::Bottom { -shift } else { shift };
            let popup = popup
                .when(!through, |popup| {
                    popup.occlude().on_hover(move |is, _, cx| {
                        over.update(cx, |state, cx| {
                            state.over_popup = *is;
                            state.moved(cx);
                        })
                    })
                })
                .fade(opacity)
                .scale(scale)
                .relative()
                // The kit rounds a place to whole px, and the web to those of the screen.
                .left(off.x)
                .top(off.y)
                .translate(px(0.), px(down))
                .on_prepaint(move |bounds, window, cx| {
                    let scale = window.scale_factor();
                    let near = |at: Pixels| px((f32::from(at) * scale).round() / scale);
                    seen.update(cx, |state, _| {
                        let at = bounds.origin - point(px(1.), px(1.)) - off;
                        let off = point(near(placed.get().x), near(placed.get().y)) - at;
                        if state.off != off {
                            state.off = off;
                            window.draw_again();
                        }
                    });
                })
                .when_some(words, |popup, words| popup.aria_label(words))
                .map(|popup| match caps {
                    Some(caps) => popup.flex().items_center().gap(px(8.)).child(content).child(caps.tinted()),
                    None => popup.child(content),
                })
                .test_support();
            deferred(Positioner::side(bounds).placement(side).offset(px(8.)).margin(px(12.)).on_position(move |to| place.set(to.bounds.origin)).child(popup)).with_priority(TOP_PRIORITY)
        });
        let (over, down, up, up_out, placed) = (state.clone(), state.clone(), state.clone(), state.clone(), state);
        let border = self.border;
        div()
            .id("tooltip")
            // The end to end tests read it as the title of what it is on.
            .when_some(title, |tooltip, title| tooltip.data("title", title))
            .absolute()
            .inset(-border)
            // A key leaves the pointer where it is: one that closes a menu brings it back to the control under it.
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(move |is, window, cx| {
                // What is behind an open menu or popover keeps quiet: that one has the user's attention.
                let quiet = *is && super::overlay::behind(window.mouse_position(), window, cx);
                over.update(cx, |state, cx| {
                    state.over = *is && !quiet;
                    state.moved(cx);
                })
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                down.update(cx, |state, cx| {
                    state.pressed = true;
                    let open = state.open;
                    state.hide(cx);
                    // The system's own over a `title` waits anew for what a press put under the pointer.
                    if through && open {
                        *cx.default_global::<Warm>() = Warm::default();
                    }
                })
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |state, _| state.pressed = false))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out.update(cx, |state, _| state.pressed = false))
            .on_prepaint(move |bounds, _, cx| placed.update(cx, |state, _| state.bounds = bounds))
            .children(popup)
    }
}
