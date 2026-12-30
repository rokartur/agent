//! The checkbox of rows too dense for [`Checkbox`](super::checkbox::Checkbox), which takes 32 px: the same look, 14 px wide.

use std::rc::Rc;

use gpui_kit::base::{self, CheckboxState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, FocusHandle, Interactivity, SharedString, Stateful, StyleRefinement, Window, div, px, transparent_black};

use super::checkbox::mark;
use super::line_icon::drawing;
use super::{OFF, focus_ring, focus_visible, off, part};
use crate::look::{fade, look};

const SIDE: f32 = 14.;

/// The box alone, or a `<label>` around it and its text, which takes the press too. Styles and events are the label's.
#[derive(IntoElement)]
pub struct NativeCheck {
    id: ElementId,
    name: SharedString,
    state: CheckboxState,
    disabled: bool,
    drop: f32,
    focus: Option<FocusHandle>,
    row: Stateful<Div>,
    label: Vec<AnyElement>,
    change: Rc<dyn Fn(bool, &mut Window, &mut App)>,
}

impl NativeCheck {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> NativeCheck {
        let id = id.into();
        NativeCheck {
            row: div().id(part(&id, "label")).flex().items_center().gap(px(8.)),
            id,
            name: name.into(),
            state: if on { CheckboxState::Checked } else { CheckboxState::Unchecked },
            disabled: false,
            drop: 0.,
            focus: None,
            label: Vec::new(),
            change: Rc::new(change),
        }
    }

    /// Neither on nor off: some of what it stands for is.
    pub fn indeterminate(mut self, indeterminate: bool) -> NativeCheck {
        if indeterminate {
            self.state = CheckboxState::Indeterminate;
        }
        self
    }

    pub fn disabled(mut self, disabled: bool) -> NativeCheck {
        self.disabled = disabled;
        self
    }

    /// The caller's own handle in place of one it keeps itself.
    pub fn focus(mut self, focus: &FocusHandle) -> NativeCheck {
        self.focus = Some(focus.clone());
        self
    }

    /// What stands after it in its label.
    pub fn label(mut self, label: impl IntoElement) -> NativeCheck {
        self.label.push(div().min_w_0().child(label).into_any_element());
        self
    }

    /// The label may wrap: the box stands in the middle of its first line, which is 20 px high.
    pub fn inline(mut self) -> NativeCheck {
        self.drop = (20. - SIDE) / 2.;
        self.row = self.row.items_start();
        self
    }
}

impl Styled for NativeCheck {
    fn style(&mut self) -> &mut StyleRefinement {
        self.row.style()
    }
}

impl InteractiveElement for NativeCheck {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.row.interactivity()
    }
}

impl RenderOnce for NativeCheck {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus.clone().unwrap_or_else(|| window.use_keyed_state(part(&self.id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone());
        let ring = (focus_visible(&focus, window) && !self.disabled).then(|| focus_ring(px(4.), 0., 1., cx));
        let on = self.state != CheckboxState::Unchecked;
        let look = look(cx);
        let hover = look.border_strong;
        let (mut empty, mut filled, mut glyph) = (fade(look.control_track, 0.9), look.control_on, look.control_glyph);
        if self.disabled {
            (empty, filled, glyph) = (fade(empty, OFF), off(filled, look), off(glyph, look));
        }
        let group: SharedString = format!("native check {:?}", self.id).into();
        let face = div()
            .id(part(&self.id, "face"))
            .absolute()
            .inset_0()
            .rounded(px(4.))
            .bg(if on { filled } else { empty })
            .when(!on, |face| face.border_1().border_color(transparent_black()))
            .when(!on && !self.disabled, |face| face.group_hover(group.clone(), move |style| style.border_color(hover)));
        let dash = if self.state == CheckboxState::Indeterminate { 1. } else { 0. };
        let (next, labelled) = (self.state != CheckboxState::Checked, !self.label.is_empty());
        let (change, pressed) = (self.change.clone(), self.change);
        let square = base::Checkbox::new(self.id)
            .state(self.state)
            .disabled(self.disabled)
            .track_focus(&focus)
            .accessibility_label(self.name)
            .relative()
            .flex_none()
            .mt(px(self.drop))
            .size(px(SIDE))
            .on_change(move |_, _, window, cx| {
                // Or its label would take the same click for one of its own.
                cx.stop_propagation();
                change(next, window, cx)
            })
            .child(face)
            .when(on, |square| square.child(div().absolute().inset_0().text_color(glyph).child(drawing(&mark(dash, 1.), 18., SIDE, 1.75))))
            .children(ring);
        if !labelled {
            return square.group(group).into_any_element();
        }
        self.row.group(group).child(square).children(self.label).when(!self.disabled, |row| row.on_click(move |_, window, cx| pressed(next, window, cx))).into_any_element()
    }
}
