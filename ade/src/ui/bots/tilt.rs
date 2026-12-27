//! A small panel that hangs askew, as `rotate()` leaves one in the web. The engine turns letters and paths, not boxes: so
//! the ground is a path, and a figure in the panel only moves to where the turn takes it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, BoxShadow, Corners, ElementId, GlobalElementId, Hsla, InspectorElementId, LayoutId, PathBuilder, Pixels, Point, Radians, Size,
    TransformationMatrix, Window, canvas, point, px,
};

/// Clockwise, in degrees.
const TURN: f32 = -1.5;

/// How the ground of the panel looks.
pub struct Ground {
    pub color: Hsla,
    pub border: Hsla,
    pub radius: Pixels,
    pub shadow: Vec<BoxShadow>,
}

/// The point the panel turns about, known once it is laid out.
pub type Middle = Rc<Cell<Point<Pixels>>>;

pub struct Tilted {
    pub child: AnyElement,
    pub ground: Ground,
    pub middle: Middle,
}

/// Something of `size` in the panel that keeps upright.
pub fn upright(child: impl IntoElement, size: Size<Pixels>, middle: Middle) -> impl IntoElement {
    let mut child = child.into_any_element();
    canvas(
        move |bounds, window, cx| {
            child.layout_as_root(size.map(AvailableSpace::Definite), window, cx);
            child.prepaint_at(bounds.origin + moved(bounds.center() - middle.get()), window, cx);
            child
        },
        |_, mut child, window, cx| child.paint(window, cx),
    )
    .flex_none()
    .w(size.width)
    .h(size.height)
}

/// How far the turn takes what is `from` the middle.
fn moved(from: Point<Pixels>) -> Point<Pixels> {
    let (sin, cos) = TURN.to_radians().sin_cos();
    point(from.x * cos - from.y * sin - from.x, from.x * sin + from.y * cos - from.y)
}

/// The outline of a box of `size` around `middle`, turned.
fn outline(mut path: PathBuilder, size: Size<Pixels>, radius: Pixels, middle: Point<Pixels>) -> PathBuilder {
    let (x, y, corner) = (size.width / 2., size.height / 2., point(radius, radius));
    path.move_to(point(-x + radius, -y));
    for (line, arc) in [
        (point(x - radius, -y), point(x, -y + radius)),
        (point(x, y - radius), point(x - radius, y)),
        (point(-x + radius, y), point(-x, y - radius)),
        (point(-x, -y + radius), point(-x + radius, -y)),
    ] {
        path.line_to(line);
        path.arc_to(corner, px(0.), false, true, arc);
    }
    path.close();
    path.rotate(TURN);
    path.translate(middle);
    path
}

impl Element for Tilted {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.middle.set(bounds.center());
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let (ground, middle) = (&self.ground, bounds.center());
        window.paint_drop_shadows(bounds, Corners::all(ground.radius), &ground.shadow);
        if let Ok(path) = outline(PathBuilder::fill(), bounds.size, ground.radius, middle).build() {
            window.paint_path(path, ground.color);
        }
        // The line runs inside the edge.
        let within = bounds.size.map(|side| side - px(1.));
        if let Ok(path) = outline(PathBuilder::stroke(px(1.)), within, ground.radius - px(0.5), middle).build() {
            window.paint_path(path, ground.border);
        }
        let middle = middle.scale(window.scale_factor());
        let back = point(middle.x * -1., middle.y * -1.);
        let turn = TransformationMatrix::unit().translate(middle).rotate(Radians(TURN.to_radians())).translate(back);
        window.with_glyph_transformation(turn, |window| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_left_of_the_panel_hangs_lower() {
        let left = moved(point(px(-100.), px(0.)));
        assert!((f32::from(left.y) - 2.62).abs() < 0.01 && (f32::from(left.x) - 0.03).abs() < 0.01, "{left:?}");
        assert!(moved(point(px(100.), px(0.))).y < px(0.));
        assert_eq!(moved(Point::default()), Point::default());
    }
}
