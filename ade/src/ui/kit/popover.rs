//! `@rokartur/ui/popover`: a panel beside its trigger that leaves the rest of the window usable.
//!
//! ```ignore
//! Popover::new("checks")
//!     .trigger(|trigger| Button::new("open").track_focus(&trigger.focus).label("Checks"))
//!     .content(|popup, window, cx| Button::new("done").on_click(closes(popup)))
//!     .align(Align::End)
//!     .w(px(320.))
//! ```

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, ClickEvent, ElementId, Entity, FocusHandle, Pixels, Point, Role, SharedString, StyleRefinement, Window, div, px};

pub use super::overlay::{Align, Initial, Side, Trigger};
use super::overlay::{Anchored, CONTEXT, Change, Close, Floating, Kind, Motion, Opens, Over, Place, Pointer, Popup, Pose};
use crate::look::elements::Asks;
use crate::look::{look, radius, raised, text};
use crate::ui::popup;

type Content = Box<dyn FnOnce(&Entity<Popup>, &mut Window, &mut App) -> AnyElement>;

/// The style methods write over the panel's look: its padding, its width, the layout of its children.
#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    trigger: Option<Box<dyn FnOnce(Trigger) -> AnyElement>>,
    content: Option<Content>,
    place: Place,
    anchor: Option<Bounds<Pixels>>,
    open: Option<bool>,
    change: Option<Change>,
    initial: Initial,
    returns: Option<FocusHandle>,
    flows: bool,
    hovers: bool,
    springs: bool,
    name: Option<SharedString>,
    style: StyleRefinement,
}

impl Popover {
    pub fn new(id: impl Into<ElementId>) -> Popover {
        Popover {
            id: id.into(),
            trigger: None,
            content: None,
            place: Place { side: Side::Bottom, align: Align::Start, offset: 6., align_offset: 0., padding: 10., corner: false },
            anchor: None,
            open: None,
            change: None,
            initial: Initial::default(),
            returns: None,
            flows: false,
            hovers: false,
            springs: false,
            name: None,
            style: StyleRefinement::default(),
        }
    }

    /// The control a click on which opens and closes it. It must track the focus handle it is given.
    pub fn trigger<E: IntoElement>(mut self, build: impl FnOnce(Trigger) -> E + 'static) -> Popover {
        self.trigger = Some(Box::new(|trigger| build(trigger).into_any_element()));
        self
    }

    /// What it shows, built only while it is open. `Popup::close` closes it from inside.
    pub fn content<E: IntoElement>(mut self, build: impl FnOnce(&Entity<Popup>, &mut Window, &mut App) -> E + 'static) -> Popover {
        self.content = Some(Box::new(|popup, window, cx| build(popup, window, cx).into_any_element()));
        self
    }

    pub fn side(mut self, side: Side) -> Popover {
        self.place.side = side;
        self
    }

    pub fn align(mut self, align: Align) -> Popover {
        self.place.align = align;
        self
    }

    /// The gap to its trigger, 6 px by default.
    pub fn offset(mut self, offset: f32) -> Popover {
        self.place.offset = offset;
        self
    }

    /// Stands beside these bounds of the window instead of its trigger.
    pub fn anchor(mut self, bounds: Bounds<Pixels>) -> Popover {
        self.anchor = Some(bounds);
        self
    }

    /// The caller decides whether it is open, and hears from `on_change` when it should not be.
    pub fn open(mut self, open: bool) -> Popover {
        self.open = Some(open);
        self
    }

    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Popover {
        self.change = Some(Rc::new(change));
        self
    }

    pub fn initial_focus(mut self, initial: Initial) -> Popover {
        self.initial = initial;
        self
    }

    /// Has the focus once it closes, instead of the trigger.
    pub fn return_focus(mut self, focus: &FocusHandle) -> Popover {
        self.returns = Some(focus.clone());
        self
    }

    /// Tab leaves it for the rest of the window, `modal={false}`.
    pub fn flows(mut self) -> Popover {
        self.flows = true;
        self
    }

    /// The pointer resting on its trigger opens it too, `openOnHover`, and it closes as the pointer leaves both.
    pub fn hovers(mut self) -> Popover {
        self.hovers = true;
        self
    }

    /// Comes and goes as the page's `popup` does, which slides nowhere.
    pub fn springs(mut self) -> Popover {
        self.springs = true;
        self
    }

    /// Its name for a screen reader, `aria-label`.
    pub fn name(mut self, name: impl Into<SharedString>) -> Popover {
        self.name = Some(name.into());
        self
    }
}

impl Styled for Popover {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A click that closes the popover it is in.
pub fn closes(popup: &Entity<Popup>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let popup = popup.clone();
    move |_, window, cx| Popup::close(&popup, window, cx)
}

/// How long the pointer rests on the trigger of a popover that [`Popover::hovers`].
const REST: Duration = Duration::from_millis(300);

fn over(popup: &Entity<Popup>, pointer: Pointer, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let this = popup.read(cx);
    match pointer {
        Pointer::Inside if !this.is_open() && this.waiting.is_none() => {
            let weak = popup.downgrade();
            let waiting = window.spawn(cx, async move |cx| {
                cx.background_executor().timer(REST).await;
                let _ = cx.update(|window, cx| {
                    if let Some(popup) = weak.upgrade() {
                        popup.update(cx, |popup, _| popup.hovered = true);
                        Popup::ask(&popup, true, window, cx);
                    }
                });
            });
            popup.update(cx, |popup, _| popup.waiting = Some(waiting));
        }
        Pointer::Outside => {
            let (trigger, panel) = (this.at.get(), this.layer.as_ref().and_then(|layer| layer.bounds.borrow().first().copied()));
            // The gap between the two is on the way from one to the other.
            let on_the_way = |panel: Bounds<Pixels>| panel.contains(&at) || panel.union(&trigger).contains(&at) && (at.y < trigger.top() || at.y > trigger.bottom());
            if this.hovered && this.is_open() && !panel.is_some_and(on_the_way) {
                Popup::close(popup, window, cx);
            }
            popup.update(cx, |popup, _| popup.waiting = None);
        }
        _ => {}
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let popup_state = Popup::of(self.id.clone(), Kind::Popover, window, cx);
        popup_state.update(cx, |popup, _| (popup.loose, popup.returns) = (self.trigger.is_none(), self.returns));
        Popup::sync(&popup_state, self.open, self.change, self.initial, window, cx);
        let state = popup_state.read(cx);
        let (open, focus, panel, at) = (state.is_open(), state.trigger.clone(), state.panel.clone(), state.at.clone());
        let motion = if self.springs { Motion::POPUP.sample_popup(&self.id, open, window, cx) } else { Motion::POPOVER.sample(&self.id, open, window, cx) };
        let opens = if self.trigger.is_some() { Opens::Click } else { Opens::Never };
        let child = match self.trigger {
            Some(trigger) => trigger(Trigger { open, focus }),
            None => div().absolute().size_0().into_any_element(),
        };
        let floating = motion.zip(self.content).map(|(Pose { opacity, shift, scale }, content)| {
            let (state, flows, name, style) = (popup_state.clone(), self.flows, self.name, self.style);
            Floating {
                at: self.anchor.map_or_else(|| at.clone(), |bounds| Rc::new(std::cell::Cell::new(bounds))),
                place: self.place,
                popup: popup_state.clone(),
                depth: 0,
                shift,
                scale,
                leaves: false,
                build: Some(Box::new(move |_, window, cx| {
                    let content = content(&state, window, cx);
                    let look = look(cx);
                    let mut surface = text(popup(cx), 400, 14., 20.)
                        .id("popover")
                        .role(Role::Dialog)
                        .child(Asks)
                        .when_some(name, |surface, name| surface.aria_label(name))
                        .key_context(CONTEXT)
                        .on_action(move |_: &Close, window, cx| Popup::close(&state, window, cx))
                        .min_w(px(192.))
                        .max_w(px(352.))
                        .rounded(radius::PANEL)
                        .border_1()
                        .border_color(look.border)
                        .map(|surface| crate::look::glass(surface, cx))
                        .p(px(14.))
                        .shadow(raised())
                        .fade(opacity);
                    surface.style().refine(&style);
                    let surface = surface.child(content);
                    if flows { surface.track_focus(&panel).into_any_element() } else { surface.focus_trap("popover", &panel).into_any_element() }
                })),
            }
        });
        let over = self.hovers.then(|| {
            let popup = popup_state.clone();
            Rc::new(move |pointer, at, window: &mut Window, cx: &mut App| over(&popup, pointer, at, window, cx)) as Over
        });
        Anchored { id: Some(self.id), child, popup: popup_state, opens, at, floating, over }
    }
}
