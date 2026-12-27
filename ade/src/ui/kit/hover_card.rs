//! `@rokartur/ui/hover-card`: a card about its trigger, which opens once the pointer has rested there a while. One is
//! open at a time, and after it the next opens almost at once.
//!
//! ```ignore
//! HoverCard::new(("session", id), row).delay(500).focus(&focus).content(|window, cx| card(session, window, cx))
//! ```

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, FocusHandle, Global, Pixels, Point, Role, StyleRefinement, Task, WeakEntity, Window, px};

use super::overlay::{Align, Anchored, Floating, Initial, Kind, Motion, Opens, Place, Pointer, Popup, Side, any_open};
use crate::look::{duration, floating as shadow, look, radius};
use crate::ui::popup;

/// How long the pointer may take from the trigger to the card.
const LEAVE: Duration = Duration::from_millis(300);
/// How long after a card closed the next one opens without the wait.
const WARM: Duration = Duration::from_millis(300);
/// Even then a pointer on its way to an open card may cross a trigger.
const INTENT: Duration = Duration::from_millis(100);
/// A pointer that moves this far is not resting.
const REST: f64 = 10.;

/// The style methods write over the card, 296 px wide with 12 px around its content.
#[derive(IntoElement)]
pub struct HoverCard {
    id: ElementId,
    child: AnyElement,
    content: Option<Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>>,
    delay: Duration,
    focus: Option<FocusHandle>,
    side: Side,
    style: StyleRefinement,
}

impl HoverCard {
    pub fn new(id: impl Into<ElementId>, trigger: impl IntoElement) -> HoverCard {
        HoverCard {
            id: id.into(),
            child: trigger.into_any_element(),
            content: None,
            delay: Duration::from_millis(360),
            focus: None,
            side: Side::Bottom,
            style: StyleRefinement::default(),
        }
    }

    /// What it shows, built only while it is open.
    pub fn content<E: IntoElement>(mut self, build: impl FnOnce(&mut Window, &mut App) -> E + 'static) -> HoverCard {
        self.content = Some(Box::new(|window, cx| build(window, cx).into_any_element()));
        self
    }

    /// How long the pointer rests on the trigger before it opens, in milliseconds.
    pub fn delay(mut self, delay: u64) -> HoverCard {
        self.delay = Duration::from_millis(delay);
        self
    }

    /// The trigger's focus: the keyboard on it opens the card too.
    pub fn focus(mut self, focus: &FocusHandle) -> HoverCard {
        self.focus = Some(focus.clone());
        self
    }

    pub fn side(mut self, side: Side) -> HoverCard {
        self.side = side;
        self
    }
}

impl Styled for HoverCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The open card of the app.
#[derive(Default)]
struct Cards {
    open: Option<WeakEntity<State>>,
    closed: Option<Instant>,
}

impl Global for Cards {}

impl Cards {
    fn warm(cx: &App) -> bool {
        cx.try_global::<Cards>().is_some_and(|cards| cards.open.is_some() || cards.closed.is_some_and(|at| cx.background_executor().now() - at < WARM))
    }

    /// `card` is no longer open.
    fn gone(card: &WeakEntity<State>, cx: &mut App) {
        let now = cx.background_executor().now();
        let cards = cx.default_global::<Cards>();
        if cards.open.as_ref() == Some(card) {
            *cards = Cards { open: None, closed: Some(now) };
        }
    }
}

struct State {
    popup: Entity<Popup>,
    delay: Duration,
    on_trigger: bool,
    on_card: bool,
    focused: bool,
    /// Escape closed it: it stays closed while the pointer rests where it is.
    dismissed: bool,
    /// It took the place of another, and only fades in.
    warm: bool,
    /// Where the pointer came to rest.
    from: Point<Pixels>,
    opening: Option<Task<()>>,
    closing: Option<Task<()>>,
}

fn show(state: &Entity<State>, window: &mut Window, cx: &mut App) {
    let popup = state.read(cx).popup.clone();
    // It would cover the menu that was opened on the same trigger.
    if popup.read(cx).is_open() || any_open(window, cx) {
        return;
    }
    let warm = Cards::warm(cx);
    if let Some(other) = cx.default_global::<Cards>().open.replace(state.downgrade()).and_then(|other| other.upgrade()) {
        let other = other.read(cx).popup.clone();
        Popup::close(&other, window, cx);
    }
    state.update(cx, |state, _| {
        (state.dismissed, state.warm) = (false, warm);
        (state.opening, state.closing) = (None, None);
    });
    Popup::ask(&popup, true, window, cx);
}

fn hide(state: &Entity<State>, window: &mut Window, cx: &mut App) {
    let popup = state.read(cx).popup.clone();
    Popup::close(&popup, window, cx);
    state.update(cx, |state, _| (state.dismissed, state.opening, state.closing) = (false, None, None));
}

fn after(state: &Entity<State>, wait: Duration, then: fn(&Entity<State>, &mut Window, &mut App), window: &mut Window, cx: &mut App) -> Task<()> {
    let state = state.downgrade();
    window.spawn(cx, async move |cx| {
        cx.background_executor().timer(wait).await;
        let _ = cx.update(|window, cx| {
            if let Some(state) = state.upgrade() {
                then(&state, window, cx);
            }
        });
    })
}

fn plan_to_open(state: &Entity<State>, window: &mut Window, cx: &mut App) {
    let this = state.read(cx);
    let opens = !this.dismissed && !this.popup.read(cx).is_open();
    let wait = if Cards::warm(cx) { INTENT } else { this.delay };
    let opening = opens.then(|| after(state, wait, show, window, cx));
    state.update(cx, |state, _| {
        state.closing = None;
        if opening.is_some() {
            state.opening = opening;
        }
    });
}

fn plan_to_close(state: &Entity<State>, window: &mut Window, cx: &mut App) {
    let this = state.read(cx);
    let stays = this.on_trigger || this.on_card || this.focused;
    let closing = (!stays).then(|| after(state, LEAVE, hide, window, cx));
    state.update(cx, |state, _| {
        state.opening = None;
        if closing.is_some() {
            state.closing = closing;
        }
    });
}

fn over(state: &Entity<State>, pointer: Pointer, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let this = state.read(cx);
    let (inside, open, from) = (this.on_trigger, this.popup.read(cx).is_open(), this.from);
    match pointer {
        Pointer::Inside if !inside || !open && (at - from).magnitude() >= REST => {
            state.update(cx, |state, _| (state.on_trigger, state.from) = (true, at));
            plan_to_open(state, window, cx);
        }
        Pointer::Outside if inside => {
            state.update(cx, |state, _| (state.on_trigger, state.dismissed) = (false, false));
            plan_to_close(state, window, cx);
        }
        Pointer::Click => show(state, window, cx),
        _ => {}
    }
}

const COLD: Motion = Motion { enter: duration::FAST, exit: duration::INSTANT, slide: Duration::from_millis(300), from: 4., to: 4. };
const NEXT: Motion = Motion { enter: Duration::from_millis(63), exit: duration::INSTANT, slide: Duration::ZERO, from: 0., to: 0. };

impl RenderOnce for HoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let popup_state = Popup::of(self.id.clone(), Kind::Card, window, cx);
        let kept = popup_state.clone();
        let state = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "hover".into()), cx, |_, cx| {
            let this = cx.weak_entity();
            cx.on_release(move |_, cx| Cards::gone(&this, cx)).detach();
            State {
                popup: kept,
                delay: self.delay,
                on_trigger: false,
                on_card: false,
                focused: false,
                dismissed: false,
                warm: false,
                from: Point::default(),
                opening: None,
                closing: None,
            }
        });
        let change = {
            let state = state.downgrade();
            Rc::new(move |open: bool, _: &mut Window, cx: &mut App| {
                if !open {
                    Cards::gone(&state, cx);
                    let _ = state.update(cx, |state, _| {
                        (state.dismissed, state.on_card) = (state.on_trigger, false);
                        (state.opening, state.closing) = (None, None);
                    });
                }
            })
        };
        popup_state.update(cx, |popup, _| popup.loose = true);
        Popup::sync(&popup_state, None, Some(change), Initial::None, window, cx);
        let (open, at, panel) = (popup_state.read(cx).is_open(), popup_state.read(cx).at.clone(), popup_state.read(cx).panel.clone());

        // The keyboard on the trigger opens it, and the focus anywhere else closes it.
        let on_it = self.focus.as_ref().is_some_and(|focus| focus.contains_focused(window, cx));
        let focused = on_it && window.last_input_was_keyboard();
        let was = state.update(cx, |state, _| {
            let was = state.focused;
            state.focused = on_it && (was || focused);
            was
        });
        let act: Option<fn(&Entity<State>, &mut Window, &mut App)> = match (was, on_it) {
            (false, _) if focused => Some(show),
            (true, false) if window.focused(cx).is_some() && !panel.contains_focused(window, cx) => Some(hide),
            (true, false) => Some(plan_to_close),
            _ if open && any_open(window, cx) => Some(hide),
            _ => None,
        };
        if let Some(act) = act {
            let state = state.clone();
            window.defer(cx, move |window, cx| act(&state, window, cx));
        }

        let motion = if state.read(cx).warm { NEXT } else { COLD };
        let floating = motion.sample(&self.id, open, window, cx).zip(self.content).map(|((opacity, shift), content)| {
            let (state, style) = (state.clone(), self.style);
            Floating {
                at: at.clone(),
                place: Place { side: self.side, align: Align::Start, offset: 8., align_offset: 0., padding: 12., corner: false },
                popup: popup_state.clone(),
                depth: 0,
                shift,
                build: Some(Box::new(move |_, window, cx| {
                    let content = content(window, cx);
                    let look = look(cx);
                    let mut card = popup(cx)
                        .id("card")
                        .role(Role::Tooltip)
                        .track_focus(&panel)
                        .w(px(296.))
                        .rounded(radius::PANEL)
                        .border_1()
                        .border_color(look.border)
                        .bg(look.surface_raised)
                        .p(px(12.))
                        .text_color(look.foreground)
                        .shadow(shadow())
                        .opacity(opacity)
                        .on_hover(move |inside, window, cx| {
                            state.update(cx, |state, _| state.on_card = *inside);
                            if *inside { state.update(cx, |state, _| state.closing = None) } else { plan_to_close(&state, window, cx) }
                        });
                    card.style().refine(&style);
                    card.child(content).into_any_element()
                })),
            }
        });
        let hears = Rc::new(move |pointer, at, window: &mut Window, cx: &mut App| over(&state, pointer, at, window, cx));
        Anchored { child: self.child, popup: popup_state, opens: Opens::Never, at, floating, over: Some(hears) }
    }
}
