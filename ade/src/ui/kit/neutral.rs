//! The part of the window whose focus rings are neutral, so that no accent there reads as the action to take: the
//! page's `--focus-outline` on the composer and the activity pill, which their menus inherited.

use std::cell::Cell;

use gpui_kit::{AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, Pixels, Window};

use crate::look::{fade, look};

thread_local! {
    /// What is being built stands in such a part.
    static NEUTRAL: Cell<bool> = const { Cell::new(false) };
}

/// The color of a focus ring where it is being built.
pub fn outline(cx: &App) -> Hsla {
    if NEUTRAL.get() { fade(look(cx).foreground, 0.45) } else { look(cx).focus_outline }
}

pub struct Neutral(AnyElement);

/// `inside` with the rings of the part it is built from: a popup is drawn after that part.
pub(super) fn inherit(inside: AnyElement) -> AnyElement {
    if NEUTRAL.get() { neutral(inside).into_any_element() } else { inside }
}

pub fn neutral(inside: impl IntoElement) -> Neutral {
    Neutral(inside.into_any_element())
}

fn within<R>(build: impl FnOnce() -> R) -> R {
    let before = NEUTRAL.replace(true);
    let built = build();
    NEUTRAL.set(before);
    built
}

impl Element for Neutral {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (within(|| self.0.request_layout(window, cx)), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, (): &mut (), window: &mut Window, cx: &mut App) {
        within(|| self.0.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, (): &mut (), (): &mut (), window: &mut Window, cx: &mut App) {
        within(|| self.0.paint(window, cx));
    }
}
