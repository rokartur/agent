//! Agent's addition: the ring of the control with the keyboard's focus, as a page's stylesheet has one `:focus-visible`
//! rule for all of them. A control that draws a ring of its own says so and gets no second one.

use crate::{App, ElementOutline, FocusId, Pixels, Role, Style};
use gpui_util::collections::FxHashSet;
use std::cell::{Cell, RefCell};

/// The ring of a control with this role, and the corners of one that has none of its own. None for no ring.
pub type FocusRing = fn(Option<Role>, &App) -> Option<(ElementOutline, Pixels)>;

thread_local! {
    static RING: Cell<Option<FocusRing>> = const { Cell::new(None) };
    /// The focus of the window being drawn.
    static FOCUS: Cell<Option<FocusId>> = const { Cell::new(None) };
    /// The controls that have drawn a ring of their own.
    static OWN: RefCell<FxHashSet<FocusId>> = RefCell::default();
}

/// Gives every control the ring `ring` tells, while a key moved the focus to it.
pub fn set_focus_ring(ring: FocusRing) {
    RING.set(Some(ring));
}

/// Whoever draws a ring for what has the focus now calls this as it builds it.
pub fn draws_own_focus_ring() {
    if let Some(focus) = FOCUS.get() {
        OWN.with_borrow_mut(|own| own.insert(focus));
    }
}

pub(crate) fn focus_is(focus: Option<FocusId>) {
    FOCUS.set(focus);
}

pub(crate) fn show(style: &mut Style, role: Option<Role>, focus: FocusId, cx: &App) {
    let Some(ring) = RING.get() else { return };
    if style.outline.is_some() || OWN.with_borrow(|own| own.contains(&focus)) {
        return;
    }
    let Some((outline, corners)) = ring(role, cx) else { return };
    style.outline = Some(outline);
    let radii = &mut style.corner_radii;
    let all = [&mut radii.top_left, &mut radii.top_right, &mut radii.bottom_right, &mut radii.bottom_left];
    if all.iter().all(|radius| radius.is_zero()) {
        all.into_iter().for_each(|radius| *radius = corners.into());
    }
}
