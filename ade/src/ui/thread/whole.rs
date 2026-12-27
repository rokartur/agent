//! Rows of a whole number of pixels: the web's virtual list rounds the height of each it measures, so that every row
//! starts on a pixel. The engine's list takes a row as high as it lays out.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, Style, Window, px, relative, size};

/// `row` laid out `width` wide, with its height rounded. Without a width yet it stays as it is.
pub fn whole(mut row: AnyElement, width: Pixels, window: &mut Window, cx: &mut App) -> AnyElement {
    if width <= px(0.) {
        return row;
    }
    let height = row.layout_as_root(size(AvailableSpace::Definite(width), AvailableSpace::MinContent), window, cx).height;
    Whole { row, width, height: height.round() }.into_any_element()
}

struct Whole {
    row: AnyElement,
    width: Pixels,
    height: Pixels,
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
        let style = Style { size: size(relative(1.).into(), self.height.into()), ..Style::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        if bounds.size.width != self.width {
            self.row.layout_as_root(size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::MinContent), window, cx);
        }
        self.row.prepaint_at(bounds.origin, window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.row.paint(window, cx);
    }
}

/// Tells `width` how wide `list` is before the list lays out its rows.
pub struct Widths {
    pub list: AnyElement,
    pub width: Rc<Cell<Pixels>>,
}

impl Element for Widths {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.list.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.width.set(bounds.size.width);
        self.list.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.list.paint(window, cx);
    }
}
