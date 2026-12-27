//! `@rokartur/ui/tooltip`: what a control does, in words over it once the pointer rests there or the keyboard gets there.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::{ElementExt as _, Placement, Positioner, TOP_PRIORITY, TestSupportExt as _, spring};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, FocusHandle, Global, MouseButton, Pixels, Role, SharedString, StyleRefinement, Subscription, Task, WeakEntity, Window, deferred, div,
    px,
};

use super::{label, motion};
use crate::look::{duration, look, mix, radius, raised, text};

const REST: Duration = Duration::from_millis(340);
/// The pointer may cross to the tooltip in this time.
const LEAVE: Duration = Duration::from_millis(100);
/// The next one opens at once for this long after another closed.
const WARM: Duration = Duration::from_millis(400);
/// The widest a text is: 240 px less the padding and the border.
const TEXT: f32 = 214.;

/// Shows `text` over `element` once the pointer rests on it. The element must be able to hold a child, which finds its place.
pub fn tip<E: StatefulInteractiveElement + ParentElement + Styled>(element: E, text: SharedString) -> E {
    Tooltip::text(text).on(element)
}

#[derive(Clone)]
enum Content {
    Text(SharedString),
    Rich(Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>),
}

/// A tooltip with more than a text, on another side, or for the keyboard too. What the web wrote in its `className` is
/// written over it with the style methods.
#[derive(Clone, IntoElement)]
pub struct Tooltip {
    content: Content,
    side: Placement,
    focus: Option<FocusHandle>,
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
        Tooltip { content, side: Placement::Top, focus: None, style: StyleRefinement::default(), border: px(0.) }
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

#[derive(Default)]
struct State {
    bounds: Bounds<Pixels>,
    /// Where the pointer is.
    over: bool,
    over_popup: bool,
    pressed: bool,
    focused: bool,
    open: bool,
    by_focus: bool,
    /// Another one was there, so this one is there without coming.
    instant: bool,
    turned: Option<Instant>,
    waiting: Option<Task<()>>,
    escape: Option<Subscription>,
}

impl State {
    fn show(&mut self, by_focus: bool, cx: &mut Context<State>) {
        self.waiting = None;
        if self.open {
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
        self.turned = Some(cx.background_executor().now());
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
        let wait = if !over { LEAVE } else if warm { Duration::ZERO } else { REST };
        if wait.is_zero() {
            return self.show(false, cx);
        }
        self.waiting = Some(cx.spawn(async move |state, cx| {
            cx.background_executor().timer(wait).await;
            let _ = state.update(cx, |state, cx| if over { state.show(false, cx) } else { state.hide(cx) });
        }));
    }
}

/// How visible the popup is, and how far from its place.
fn pose(state: &State, reduced: bool, now: Instant) -> (f32, f32, bool) {
    let Some(turned) = state.turned else { return (0., 0., false) };
    let still = reduced || state.instant && state.open;
    let lasts = if state.open { duration::EXIT } else { duration::INSTANT };
    let at = if still { 1. } else { (now.saturating_duration_since(turned).as_secs_f32() / lasts.as_secs_f32()).min(1.) };
    if state.open {
        let come = motion::spring_curve().sample(at);
        (come, 3. * (1. - come), at < 1.)
    } else {
        (1. - motion::easing(motion::STANDARD).sample(at), 0., at < 1.)
    }
}

impl RenderOnce for Tooltip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state("tooltip", cx, |_, _| State::default());
        // It comes with the focus the keyboard or the program gave, not with the one of a press.
        let focused = self.focus.as_ref().is_some_and(|focus| focus.is_focused(window));
        if focused != state.read(cx).focused {
            state.update(cx, |state, cx| {
                state.focused = focused;
                if focused && !state.pressed {
                    state.show(true, cx);
                } else if !focused && state.by_focus {
                    state.hide(cx);
                }
            });
        }
        let now = cx.background_executor().now();
        let (opacity, away, moving) = pose(state.read(cx), look(cx).reduced_motion, now);
        if moving {
            window.request_animation_frame();
        }
        let bounds = state.read(cx).bounds;
        let side = self.side;
        let popup = (opacity > 0.).then(|| {
            let words = if let Content::Text(words) = &self.content { Some(words.clone()) } else { None };
            let content = match self.content {
                Content::Text(words) => {
                    let style = label::styled(window, look(cx).popup.clone(), 400, 12., look(cx).background);
                    let width = f32::from(label::width(words.clone(), 0., &style, window)).ceil().min(TEXT);
                    let width = spring("tooltip width", width, motion::MORPH, window, cx);
                    motion::crossfade("tooltip text", &words, 12., |words| words, window, cx).w(px(width)).into_any_element()
                }
                Content::Rich(content) => content(window, cx),
            };
            let look = look(cx);
            let mut popup = text(crate::ui::popup(cx), 400, 12., 16.)
                .id("tooltip popup")
                .role(Role::Tooltip)
                .max_w(px(240.))
                .px(px(12.))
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
            let over = state.clone();
            let popup = popup
                .occlude()
                .opacity(opacity)
                .relative()
                .top(px(if side == Placement::Bottom { -away } else { away }))
                .on_hover(move |is, _, cx| {
                    over.update(cx, |state, cx| {
                        state.over_popup = *is;
                        state.moved(cx);
                    })
                })
                .when_some(words, |popup, words| popup.aria_label(words))
                .child(content)
                .test_support();
            deferred(Positioner::side(bounds).placement(side).offset(px(8.)).margin(px(12.)).child(popup)).with_priority(TOP_PRIORITY)
        });
        let (over, down, up, up_out, placed) = (state.clone(), state.clone(), state.clone(), state.clone(), state);
        let border = self.border;
        div()
            .id("tooltip")
            .absolute()
            .inset(-border)
            .on_hover(move |is, _, cx| {
                over.update(cx, |state, cx| {
                    state.over = *is;
                    state.moved(cx);
                })
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                down.update(cx, |state, cx| {
                    state.pressed = true;
                    state.hide(cx);
                })
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |state, _| state.pressed = false))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out.update(cx, |state, _| state.pressed = false))
            .on_prepaint(move |bounds, _, cx| placed.update(cx, |state, _| state.bounds = bounds))
            .children(popup)
    }
}
