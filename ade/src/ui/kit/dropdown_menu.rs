//! `@rokartur/ui/dropdown-menu`: a list of commands under a button that names what it changes.
//!
//! ```ignore
//! dropdown_menu("sort")
//!     .trigger(|trigger| Button::new("open", "Recent", trigger))
//!     .content(|items, _, _| items.item(Item::new("Name").icon("arrow-down-a-z")))
//! ```

use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, SharedString, StyleRefinement, Transformation, Window, div, percentage, px, transparent_black,
};

use super::menu::{Align, Dress, Menu, Trigger};
use super::overlay::ease_spring;
use super::{focus_ring, focus_visible};
use crate::look::{duration, fade, look, mix, radius, text};
use crate::ui::icons::icon;

/// A menu whose rows have their icons in a column of their own; its other options are those of [`Menu`].
pub fn dropdown_menu(id: impl Into<ElementId>) -> Menu {
    Menu::new(id).dress(Dress::Dropdown).align(Align::End)
}

/// The button of a dropdown menu: an icon, its label and a chevron, or children in place of the three. The style methods
/// write over its look.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    trigger: Trigger,
    icon: Option<AnyElement>,
    children: Vec<AnyElement>,
    disabled: bool,
    style: StyleRefinement,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, trigger: Trigger) -> Button {
        Button { id: id.into(), label: label.into(), trigger, icon: None, children: Vec::new(), disabled: false, style: StyleRefinement::default() }
    }

    pub fn icon(mut self, name: &str, size: f32) -> Button {
        self.icon = Some(icon(name, size).into_any_element());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Button {
        self.disabled = disabled;
        self
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Trigger { open, focus } = self.trigger;
        let turned = chevron(&self.id, 15., open, window, cx);
        let look = look(cx);
        let held = mix(look.surface_muted, 0.45, look.border);
        let (back, hover) = if look.dark { (transparent_black(), fade(look.control_track, 0.3)) } else { (look.background, look.surface_muted) };
        let (strong, muted, secondary) = (look.border_strong, look.text_muted, look.text_secondary);
        let corners = self.style.corner_radii.top_left.map_or(radius::CONTROL.into(), |corner| corner.to_pixels(window.rem_size()));
        let ring = focus_visible(&focus, window).then(|| focus_ring(corners, 1., 1., cx));
        let mut button = text(div().id(self.id), 500, 14., 20.)
            .role(gpui_kit::Role::Button)
            .aria_label(self.label.clone())
            .aria_expanded(open)
            .aria_disabled(self.disabled)
            .track_focus(&focus.tab_stop(!self.disabled))
            .relative()
            .flex()
            .min_h(px(32.))
            .max_w_full()
            .items_center()
            .gap(px(6.))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(if open { strong } else { look.border })
            .bg(if open { look.surface_muted } else { back })
            .px(px(10.))
            .text_color(look.foreground)
            .when(!self.disabled, |button| button.cursor_pointer())
            .transition_colors(duration::FAST);
        button.style().refine(&self.style);
        button
            .when(!open && !self.disabled, |button| button.hover(move |style| style.border_color(strong).bg(hover)))
            .when(!self.disabled, |button| button.active(move |style| style.border_color(strong).bg(held)))
            .map(|button| {
                if !self.children.is_empty() {
                    return button.children(self.children);
                }
                button
                    .children(self.icon.map(|icon| div().flex().flex_none().text_color(secondary).child(icon)))
                    .child(Whole { label: self.label, line: None })
                    .child(div().flex_none().text_color(muted).child(turned))
            })
            .children(ring)
    }
}

/// A label as wide as whole pixels, as the web measures it to animate its width.
struct Whole {
    label: SharedString,
    line: Option<AnyElement>,
}

impl Element for Whole {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let wide = window.text_system().shape_line(self.label.clone(), size, &[style.to_run(self.label.len())], None).width();
        let line = self.line.insert(div().w(wide.ceil()).min_w_0().truncate().child(self.label.clone()).into_any_element());
        (line.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        if let Some(line) = &mut self.line {
            line.prepaint(window, cx);
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        if let Some(line) = &mut self.line {
            line.paint(window, cx);
        }
    }
}

/// The chevron of a control that opens a list under it: it turns over while the list is open.
pub(super) fn chevron(id: &ElementId, size: f32, open: bool, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), "chevron".into());
    let turn = transition(id, if open { 0.5 } else { 0. }, Transition::new(duration::CONSIDERED).easing(ease_spring()), window, cx);
    icon("chevron-down", size).transform(Transformation::rotate(percentage(turn)))
}
