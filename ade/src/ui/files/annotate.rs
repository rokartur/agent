//! Drawing on a picture (`annotate.ts`): the shapes, their geometry, the eraser and undo. Places are pixels of the
//! picture itself, so what is drawn at any zoom lands where it was put. Tools, colors and proportions follow T3 Code's
//! ImageAnnotationOverlay.

/// A place in the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct At {
    pub x: f32,
    pub y: f32,
}

pub const fn at(x: f32, y: f32) -> At {
    At { x, y }
}

impl At {
    fn to(self, other: At) -> f32 {
        (other.x - self.x).hypot(other.y - self.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Draw,
    Arrow,
    Rectangle,
    Text,
    Erase,
}

impl Tool {
    pub const ALL: [(Tool, &str, &str); 5] =
        [(Tool::Draw, "Draw", "D"), (Tool::Arrow, "Arrow", "A"), (Tool::Rectangle, "Rectangle", "R"), (Tool::Text, "Text", "T"), (Tool::Erase, "Erase", "E")];

    pub fn of_key(key: &str) -> Option<Tool> {
        Self::ALL.iter().find(|(_, _, own)| own.eq_ignore_ascii_case(key)).map(|(tool, ..)| *tool)
    }
}

/// A color of a shape; the first is the app's accent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Accent,
    Rgb(u32),
}

pub const INKS: [Ink; 6] = [Ink::Accent, Ink::Rgb(0xef4444), Ink::Rgb(0xf59e0b), Ink::Rgb(0x22c55e), Ink::Rgb(0xffffff), Ink::Rgb(0)];

/// A stroke's width and a label's height on the screen.
pub const STROKE: f32 = 4.;
pub const LABEL: f32 = 20.;
const HEAD_ANGLE: f32 = std::f32::consts::PI / 7.;
pub const LINE_HEIGHT: f32 = 1.2;

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    /// Drawn by hand, `width` wide.
    Stroke {
        width: f32,
        points: Vec<At>,
    },
    Rectangle {
        width: f32,
        from: At,
        to: At,
    },
    Arrow {
        width: f32,
        from: At,
        to: At,
    },
    Text {
        size: f32,
        at: At,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub ink: Ink,
    pub form: Form,
}

pub type Size = (f32, f32);

pub fn clamp(point: At, size: Size) -> At {
    at(point.x.clamp(0., size.0), point.y.clamp(0., size.1))
}

/// Adds `point` to a stroke, unless it is closer than `spacing` to the last one.
pub fn add_point(points: &mut Vec<At>, point: At, size: Size, spacing: f32) {
    let next = clamp(point, size);
    if points.last().is_none_or(|last| last.to(next) >= spacing) {
        points.push(next);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(At),
    Line(At),
    /// A curve towards the first place, ending in the second.
    Curve(At, At),
}

/// A stroke as a curve through the middles of its points, so the hand's corners come out round.
pub fn stroke_steps(points: &[At]) -> Vec<Step> {
    let Some(first) = points.first() else { return Vec::new() };
    let mut steps = vec![Step::Move(*first)];
    // One point still paints: round ends turn a hair of a line into a dot.
    if points.len() == 1 {
        steps.push(Step::Line(at(first.x + 0.01, first.y)));
        return steps;
    }
    for pair in points[1..].windows(2) {
        steps.push(Step::Curve(pair[0], at((pair[0].x + pair[1].x) / 2., (pair[0].y + pair[1].y) / 2.)));
    }
    steps.push(Step::Line(points[points.len() - 1]));
    steps
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
    pub left: At,
    pub right: At,
    /// Where the shaft stops, so its round end does not show beside the tip.
    pub base: At,
}

/// The head of an arrow; none for one so short that it was a slip of the hand.
pub fn arrow_head(from: At, to: At, width: f32) -> Option<Head> {
    let reach = from.to(to);
    if reach < width.max(4.) {
        return None;
    }
    let length = (width * 4.5).min(reach * 0.65);
    let angle = (to.y - from.y).atan2(to.x - from.x);
    let corner = |turn: f32| at(to.x - length * (angle + turn).cos(), to.y - length * (angle + turn).sin());
    let depth = length * HEAD_ANGLE.cos();
    Some(Head { left: corner(HEAD_ANGLE), right: corner(-HEAD_ANGLE), base: at(to.x - depth * angle.cos(), to.y - depth * angle.sin()) })
}

fn to_segment(point: At, a: At, b: At) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let span = dx * dx + dy * dy;
    let along = if span > 0. { (((point.x - a.x) * dx + (point.y - a.y) * dy) / span).clamp(0., 1.) } else { 0. };
    point.to(at(a.x + along * dx, a.y + along * dy))
}

impl Shape {
    /// Whether `point` touches it, within `tolerance` of its ink. `measure` gives the width of a text of a size.
    pub fn hit(&self, point: At, tolerance: f32, measure: &impl Fn(&str, f32) -> f32) -> bool {
        match &self.form {
            Form::Text { size, at, text } => {
                let (x, y) = (point.x - at.x, point.y - at.y);
                x >= -tolerance && x <= measure(text, *size) + tolerance && y >= -tolerance && y <= size * LINE_HEIGHT + tolerance
            }
            Form::Arrow { width, from, to } => to_segment(point, *from, *to) <= tolerance + width / 2.,
            Form::Rectangle { width, from, to } => {
                let corners = [*from, at(to.x, from.y), *to, at(from.x, to.y), *from];
                corners.windows(2).any(|side| to_segment(point, side[0], side[1]) <= tolerance + width / 2.)
            }
            Form::Stroke { width, points } => match points.as_slice() {
                [only] => only.to(point) <= tolerance + width / 2.,
                points => points.windows(2).any(|part| to_segment(point, part[0], part[1]) <= tolerance + width / 2.),
            },
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct History {
    pub shapes: Vec<Shape>,
    past: Vec<Vec<Shape>>,
}

impl History {
    /// A step that can be taken back; the same shapes again are none.
    pub fn commit(&mut self, shapes: Vec<Shape>) {
        if shapes != self.shapes {
            self.past.push(std::mem::replace(&mut self.shapes, shapes));
            if self.past.len() > 100 {
                self.past.remove(0);
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(shapes) = self.past.pop() {
            self.shapes = shapes;
        }
    }

    /// Takes the topmost shape under `point` away; false when there is none.
    pub fn erase(&mut self, point: At, tolerance: f32, measure: impl Fn(&str, f32) -> f32) -> bool {
        let Some(found) = self.shapes.iter().rposition(|shape| shape.hit(point, tolerance, &measure)) else { return false };
        let mut shapes = self.shapes.clone();
        shapes.remove(found);
        self.commit(shapes);
        true
    }
}

/// Pixels of the picture to one on the screen, where it is shown `shown` large.
pub fn scale(natural: Size, shown: Size) -> f32 {
    if shown.0 <= 0. || shown.1 <= 0. { 1. } else { (natural.0 / shown.0).max(natural.1 / shown.1) }
}

/// The name of the marked copy, which is always a PNG.
pub fn png_name(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| if stem.is_empty() { name } else { stem });
    format!("{stem}.png")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = (200., 100.);

    fn stroke(points: &[(f32, f32)]) -> Shape {
        Shape { ink: INKS[1], form: Form::Stroke { width: 4., points: points.iter().map(|(x, y)| at(*x, *y)).collect() } }
    }

    fn arrow(from: At, to: At) -> Shape {
        Shape { ink: INKS[3], form: Form::Arrow { width: 4., from, to } }
    }

    fn label(place: At, text: &str) -> Shape {
        Shape { ink: INKS[4], form: Form::Text { size: 20., at: place, text: text.into() } }
    }

    fn measure(text: &str, size: f32) -> f32 {
        text.len() as f32 * size * 0.5
    }

    #[test]
    fn tools_have_their_keys() {
        assert_eq!(["d", "A", "t", "e", "x", "enter"].map(Tool::of_key), [Some(Tool::Draw), Some(Tool::Arrow), Some(Tool::Text), Some(Tool::Erase), None, None]);
    }

    #[test]
    fn a_click_is_a_dot_two_points_a_line_and_more_a_curve_through_the_middles() {
        assert_eq!(stroke_steps(&[at(5., 5.)]), [Step::Move(at(5., 5.)), Step::Line(at(5.01, 5.))]);
        assert_eq!(stroke_steps(&[at(0., 0.), at(10., 0.)]), [Step::Move(at(0., 0.)), Step::Line(at(10., 0.))]);
        assert_eq!(
            stroke_steps(&[at(0., 0.), at(10., 0.), at(10., 10.), at(20., 10.)]),
            [Step::Move(at(0., 0.)), Step::Curve(at(10., 0.), at(10., 5.)), Step::Curve(at(10., 10.), at(15., 10.)), Step::Line(at(20., 10.))]
        );
        let mut points = vec![];
        for (x, y) in [(10., 10.), (11., 10.), (500., -40.)] {
            add_point(&mut points, at(x, y), SIZE, 2.);
        }
        assert_eq!(points, [at(10., 10.), at(200., 0.)]);
    }

    #[test]
    fn a_short_arrow_has_a_short_head_and_a_tiny_one_none() {
        let head = arrow_head(at(0., 0.), at(100., 0.), 4.).unwrap();
        assert!((head.left.x - (100. - 18. * HEAD_ANGLE.cos())).abs() < 1e-3 && (head.left.y + 18. * HEAD_ANGLE.sin()).abs() < 1e-3);
        assert!((arrow_head(at(0., 0.), at(10., 0.), 4.).unwrap().left.x - (10. - 6.5 * HEAD_ANGLE.cos())).abs() < 1e-3);
        assert_eq!(arrow_head(at(0., 0.), at(3., 0.), 4.), None);
    }

    #[test]
    fn the_eraser_hits_ink_and_takes_the_topmost_shape_only() {
        let hit = |shape: &Shape, x, y, tolerance| shape.hit(at(x, y), tolerance, &measure);
        let line = stroke(&[(0., 0.), (100., 0.)]);
        assert!(hit(&line, 50., 5., 4.) && !hit(&line, 50., 7., 4.) && hit(&line, 104., 0., 4.) && hit(&stroke(&[(20., 20.)]), 22., 21., 4.));
        let text = label(at(10., 10.), "note");
        assert!(hit(&text, 45., 20., 0.) && !hit(&text, 55., 20., 0.) && !hit(&text, 20., 40., 0.));
        let (below, above, far) = (stroke(&[(0., 50.), (200., 50.)]), arrow(at(100., 0.), at(100., 100.)), label(at(150., 80.), "x"));
        let mut history = History { shapes: vec![below.clone(), above, far.clone()], past: vec![] };
        assert!(!history.erase(at(5., 5.), 4., measure));
        assert!(history.erase(at(100., 50.), 4., measure));
        assert_eq!(history.shapes, [below, far]);
        history.undo();
        assert_eq!((history.shapes.len(), history.can_undo()), (3, false));
        history.commit(history.shapes.clone());
        assert!(!history.can_undo());
    }

    #[test]
    fn the_copy_is_a_png_of_the_pictures_size() {
        assert_eq!((scale((2000., 1000.), (500., 250.)), scale((100., 100.), (400., 400.)), scale((100., 100.), (0., 0.))), (4., 0.25, 1.));
        assert_eq!(["photo.final.jpg", "shot.webp", "pasted", ".png"].map(png_name), ["photo.final.png", "shot.png", "pasted.png", ".png.png"]);
    }
}
