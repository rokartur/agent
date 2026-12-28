//! Where everything on an app icon is, on Icon Composer's canvas of 1024 pixels (`app-icon-drawing.ts`). The script
//! `scripts/app-icons.ts` puts the bodies there with the same numbers, and `tests/app-icons.json` holds both to them.

use std::f64::consts::{FRAC_PI_2, PI};

use super::icons::{Distance, Icon, Mood, Shape, Tone};
use crate::look::color;
use crate::ui::bots::{Drawing, MIDDLE};

type Point = [f64; 2];
/// The outlines an eye is made of.
type Eye = Vec<Vec<Point>>;

// ---- where a figure stands ----

#[derive(Clone, Copy)]
struct Frame {
    /// Where the middle of a figure's drawing lands on the canvas, and the pixels to a unit of it.
    at: Point,
    scale: f64,
    /// The degrees a figure leans and its face looks right, and the ball its eyes sit on, in pixels of the canvas.
    lean: f64,
    turn: f64,
    ball: f64,
}

/// What a figure has unless it says otherwise.
fn usual(distance: Distance) -> Frame {
    let [lean, turn, ball] = match distance {
        Distance::Close => [-10., 14., 520.],
        Distance::Medium => [-14., 20., 390.],
        Distance::Far => [-14., 20., 285.],
    };
    Frame { at: [0.; 2], scale: 1., lean, turn, ball }
}

/// Set by eye, so what one knows the figure by shows at every distance: an ear, the ghost's hem, the arms of the star.
fn frame_of(drawing: Drawing, distance: Distance) -> Frame {
    use Drawing::*;
    let at = |x: f64, y: f64, scale: f64| Frame { at: [x, y], scale, ..usual(distance) };
    // How a plain ball looks and leans on Grok Bot's icon. Shown whole, it would have its eyes on its edge, and the
    // others are drawn from the front, so they all turn less.
    let grok = |frame: Frame, ball: f64| Frame { lean: -35.5, turn: 34.75, ball, ..frame };
    match distance {
        Distance::Close => match drawing {
            Pebble => grok(at(400., 770., 64.), 590.),
            Ghost => at(370., 455., 50.),
            Cat => at(425., 680., 54.),
            Bear => at(420., 680., 54.),
            Bunny => at(410., 610., 58.),
            Bull => at(524., 655., 45.),
            Sprout => at(480., 600., 56.),
            Drop => at(455., 665., 55.),
            Gem => at(350., 650., 56.),
            Cloud => at(330., 620., 55.),
            Star => Frame { ball: 450., ..at(365., 625., 59.) },
            Flower => at(340., 690., 60.),
        },
        Distance::Medium => match drawing {
            Pebble => grok(at(410., 644., 49.4), 470.),
            Ghost => at(486., 497., 41.5),
            Cat => at(520., 642., 40.4),
            Bear => at(542., 653., 39.5),
            Bunny => at(470., 618., 43.2),
            Bull => at(557., 655., 38.9),
            Sprout => at(485., 669., 42.8),
            Drop => at(475., 629., 47.8),
            // Shown whole in the middle, so these are smaller, with room around them.
            Gem => Frame { ball: 340., ..at(512., 512., 34.9) },
            Cloud => Frame { lean: -9., ball: 340., ..at(494., 479., 36.5) },
            Star => Frame { ball: 305., ..at(537., 519., 37.2) },
            Flower => Frame { ball: 340., ..at(512., 512., 35.6) },
        },
        Distance::Far => match drawing {
            Pebble => at(512., 512., 26.9),
            Ghost => at(492., 490., 28.4),
            Cat => at(525., 530., 27.2),
            Bear => at(540., 537., 26.7),
            Bunny => at(494., 541., 28.3),
            Bull => at(550., 536., 26.8),
            Sprout => at(506., 554., 26.8),
            Drop => at(497., 525., 28.5),
            Gem => at(512., 512., 27.2),
            Cloud => Frame { lean: -9., ..at(497., 485., 29.6) },
            Star => Frame { ball: 250., ..at(532., 518., 29.5) },
            Flower => at(512., 512., 27.9),
        },
    }
}

/// The same for Agent's mark, from the middle of its head.
fn mark(distance: Distance) -> Frame {
    let (at, scale) = match distance {
        Distance::Close => ([500., 508.], 2.9),
        Distance::Medium => ([602., 498.], 2.2),
        Distance::Far => ([571., 495.], 1.4),
    };
    Frame { at, scale, lean: -16., ..usual(distance) }
}

const HEAD: Point = [622., 506.];

/// The transform that has `x`, `y` of a drawing land on its place.
fn put([x, y]: Point, Frame { at: [left, top], scale, lean, .. }: Frame) -> String {
    format!("translate({left} {top}) rotate({lean}) scale({scale}) translate({} {})", -x, -y)
}

// ---- the eyes ----

/// Points to a curve.
const STEPS: usize = 24;

fn along(count: usize) -> impl Iterator<Item = f64> {
    (0..=count).map(move |step| step as f64 / count as f64)
}

/// A line with round ends, `half` as wide to each side. `rise` bends it into an arc whose middle is that much higher.
fn line([ax, ay]: Point, [bx, by]: Point, half: f64, rise: f64) -> Vec<Point> {
    let (chord, lies) = ((bx - ax).hypot(by - ay) / 2., (by - ay).atan2(bx - ax));
    // Half of the arc's angle, and its radius. A straight line is an arc that hardly bends.
    let wide = 2. * (if rise == 0. { 1e-4 } else { rise } / chord).atan();
    let radius = chord / wide.sin();
    // The edge at `t` of the way, on the side that is `turn` from where the line goes.
    let edge = |t: f64, turn: f64| {
        let angle = wide * (2. * t - 1.);
        let (x, y) = (radius * angle.sin(), radius * (angle.cos() - wide.cos()));
        let out = lies - angle + turn;
        [(ax + bx) / 2. + x * lies.cos() - y * lies.sin() + half * out.cos(), (ay + by) / 2. + x * lies.sin() + y * lies.cos() + half * out.sin()]
    };
    let there = along(STEPS).map(|t| edge(t, FRAC_PI_2));
    let around = along(STEPS).map(|t| edge(1., FRAC_PI_2 - t * PI));
    let back = along(STEPS).map(|t| edge(1. - t, -FRAC_PI_2));
    there.chain(around).chain(back).chain(along(STEPS).map(|t| edge(0., -FRAC_PI_2 - t * PI))).collect()
}

/// Straight sides, and in each corner a circle of its own size.
fn rounded(corners: &[[f64; 3]]) -> Vec<Point> {
    let count = corners.len();
    let corner = |index: usize| {
        let [x, y, round] = corners[index];
        let towards = |[cx, cy, _]: [f64; 3]| (cy - y).atan2(cx - x);
        let (before, after) = (towards(corners[(index + count - 1) % count]), towards(corners[(index + 1) % count]));
        // Half of the angle between the sides, and the way to the middle of the circle.
        let half = (before - after).sin().atan2((before - after).cos()) / 2.;
        let middle = after + half;
        let far = round / half.sin().abs();
        let (mx, my) = (x + far * middle.cos(), y + far * middle.sin());
        let sweep = half.signum() * PI - 2. * half;
        along(STEPS).map(move |t| {
            let angle = middle + PI + sweep * (t - 0.5);
            [mx + round * angle.cos(), my + round * angle.sin()]
        })
    };
    (0..count).flat_map(corner).collect()
}

/// An eye under a lid that is `outer` high at the temple and `inner` high at the nose.
fn lidded(outer: f64, inner: f64) -> Eye {
    vec![rounded(&[[-17., outer, 4.], [17., inner, 4.], [17., -26., 16.9], [-17., -26., 16.9]])]
}

/// The usual curve of a heart, its tip and its notch made rounder.
fn heart(t: f64) -> Point {
    let angle = 2. * PI * t;
    let high = 13. * angle.cos() - 5. * (2. * angle).cos() - 2. * (3. * angle).cos() - (4. * angle).cos();
    [17. * angle.sin().powi(3) + 8. * angle.sin(), 1.5 * high + 3.]
}

/// The left eye of a mood, and the right one where it is not the left one mirrored. In hundredths of a radian on the
/// ball, from the eye's middle up and towards the nose. The open eye has the size measured on Grok Bot's icon.
fn eyes(mood: Mood) -> (Eye, Option<Eye>) {
    let open = || vec![line([0., -14.2], [0., 14.2], 13.9, 0.)];
    let arch = || vec![line([-16., -8.], [16., -8.], 8., 13.)];
    let left = match mood {
        Mood::Calm => open(),
        Mood::Happy => arch(),
        Mood::Laughing => vec![line([-15., 16.], [12., 0.], 7., 0.), line([12., 0.], [-15., -16.], 7., 0.)],
        Mood::Winking => return (open(), Some(arch())),
        Mood::Loving => vec![along(4 * STEPS).map(heart).collect()],
        Mood::Starry => {
            let tip = |index: usize| {
                let (angle, far, round) = (index as f64 * PI / 5., if index % 2 == 1 { 15. } else { 30. }, if index % 2 == 1 { 2. } else { 4. });
                [far * angle.sin(), far * angle.cos(), round]
            };
            vec![rounded(&(0..10).map(tip).collect::<Vec<_>>())]
        }
        Mood::Surprised => vec![line([0., -2.], [0., 2.], 22., 0.)],
        Mood::Bored => lidded(9., 9.),
        Mood::Sleepy => vec![line([-17., 3.], [17., 3.], 6.5, -9.)],
        Mood::Sad => lidded(2., 22.),
        Mood::Angry => lidded(22., 2.),
        Mood::Dizzy => vec![line([-15., 15.], [15., -15.], 7., 0.), line([-15., -15.], [15., 15.], 7., 0.)],
    };
    (left, None)
}

/// More points on long sides, as the ball bends them too.
fn divided(shape: &[Point]) -> impl Iterator<Item = Point> {
    shape.iter().enumerate().flat_map(move |(index, [x, y])| {
        let [nx, ny] = shape[(index + 1) % shape.len()];
        let count = ((nx - x).hypot(ny - y) / 3.).ceil() as usize;
        (0..count).map(move |step| [x + (nx - x) * step as f64 / count as f64, y + (ny - y) * step as f64 / count as f64])
    })
}

/// Both eyes. `lay` puts a point of an eye on its side of the drawing, -1 or 1, where the nose is on the other.
fn both(mood: Mood, lay: impl Fn(&Eye, f64) -> Eye) -> Eye {
    let (left, right) = eyes(mood);
    [lay(&left, -1.), lay(right.as_ref().unwrap_or(&left), 1.)].concat()
}

fn path(eyes: &Eye) -> String {
    let shape = |shape: &Vec<Point>| format!("M{}Z", shape.iter().map(|[x, y]| format!("{x:.3} {y:.3}")).collect::<Vec<_>>().join("L"));
    eyes.iter().map(shape).collect()
}

/// Degrees between the eyes and up from the middle of the ball, as measured on Grok Bot's icon.
const APART: f64 = 34.5;
const UP: f64 = 12.5;

/// Eyes on a ball that looks `turn` degrees right, the point between them at `x` and `y`.
fn on_ball(mood: Mood, ball: f64, turn: f64, x: f64, y: f64) -> Eye {
    let (sin, cos) = UP.to_radians().sin_cos();
    let right = |side: f64| (turn + side * APART / 2.).to_radians();
    let middle = -sin * (right(-1.).cos() + right(1.).cos()) / 2.;
    both(mood, |eye, side| {
        let bent = |[across, high]: Point| {
            let (a, h) = (right(side) - side * across / 100., high / 100.);
            let down = -(h.sin() * cos + a.cos() * h.cos() * sin);
            [x + a.sin() * h.cos() * ball, y + (down - middle) * ball]
        };
        eye.iter().map(|shape| divided(shape).map(bent).collect()).collect()
    })
}

/// Eyes on the head of the mark, which is flat, so they are too, the far one narrower.
fn on_head(mood: Mood) -> Eye {
    // Made longer, not stretched, an open eye keeps its round ends.
    let open = |side: f64| mood == Mood::Calm || (mood == Mood::Winking && side < 0.);
    both(mood, |eye, side| {
        let [middle, wide, tall] = if side < 0. { [575., 1.87, 2.06] } else { [669., 1.55, 1.94] };
        if open(side) {
            let reach = 28.1 * tall - 13.9 * wide;
            return vec![line([middle, HEAD[1] - reach], [middle, HEAD[1] + reach], 13.9 * wide, 0.)];
        }
        eye.iter().map(|shape| shape.iter().map(|[x, y]| [middle - side * wide * x, HEAD[1] - tall * y]).collect()).collect()
    })
}

/// The eyes of an icon, and the transform that puts them on the canvas.
fn draw_eyes(Icon { shape, distance, mood, .. }: Icon) -> (Eye, String) {
    let Shape::Figure(drawing) = shape else { return (on_head(mood), put(HEAD, mark(distance))) };
    let frame = frame_of(drawing, distance);
    // The pebble leans too far to read a mood on it. As a ball it has nothing that its eyes must stay in line with.
    let Frame { lean, turn, .. } = if drawing == Drawing::Pebble && mood != Mood::Calm { usual(distance) } else { frame };
    (on_ball(mood, frame.ball / frame.scale, turn, MIDDLE, drawing.eyes()), put([MIDDLE, MIDDLE], Frame { lean, ..frame }))
}

/// A mood from the front, as an icon of the text's color.
pub fn face(mood: Mood) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-75 -75 150 150"><path d="{}"/></svg>"#, path(&on_ball(mood, 100., 0., 0., 0.)))
}

pub fn eye_color(tone: Tone) -> &'static str {
    if tone == Tone::White { "#0b0b0d" } else { "#ffffff" }
}

/// The eyes for the rendered body, as measured on Icon Composer's glass: a dark rim at the sides and a soft shadow.
pub fn eyes_picture(icon: Icon) -> String {
    let (eyes, place) = draw_eyes(icon);
    let rim = color::parse(&format!("color-mix(in srgb, {} 75%, #000)", icon.tone.colors()[1]), &|_| None).unwrap_or_default();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1024" height="1024" viewBox="0 0 1024 1024">
<defs><path id="eyes" transform="{place}" d="{}"/>
<filter id="soft" x="-1" y="-1" width="3" height="3"><feGaussianBlur stdDeviation="22.5"/></filter></defs>
<g opacity=".11" filter="url(#soft)"><use xlink:href="#eyes" y="34"/></g>
<g fill="{}"><use xlink:href="#eyes" x="-4"/><use xlink:href="#eyes" x="4"/></g>
<use xlink:href="#eyes" fill="{}"/></svg>"##,
        path(&eyes),
        &color::hex(rim)[..7],
        eye_color(icon.tone)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the drawing of the script comes to: the place, how many points there are, and how much they are together.
    #[test]
    fn the_eyes_are_where_the_script_that_renders_the_bodies_has_them() {
        let known: std::collections::BTreeMap<String, (String, usize, f64, f64)> = serde_json::from_str(include_str!("../../../tests/app-icons.json")).unwrap();
        assert!(known.len() > 50);
        for (name, (place, count, x, y)) in known {
            let (eyes, stands) = draw_eyes(name.parse().unwrap());
            // As the path has them, with three digits.
            let path = path(&eyes);
            let numbers: Vec<f64> = path.split(|letter: char| "MLZ ".contains(letter)).filter(|word| !word.is_empty()).map(|word| word.parse().unwrap()).collect();
            let points: Vec<&[f64]> = numbers.chunks_exact(2).collect();
            let sum = |axis: usize| points.iter().map(|point| point[axis]).sum::<f64>();
            assert_eq!((&stands, points.len()), (&place, count), "{name}");
            assert!((sum(0) - x).abs() < 0.01 && (sum(1) - y).abs() < 0.01, "{name}: {} {}, not {x} {y}", sum(0), sum(1));
        }
    }

    #[test]
    fn a_face_looks_ahead() {
        for mood in Mood::ALL {
            let eyes = on_ball(*mood, 100., 0., 0., 0.).concat();
            let reach = eyes.iter().flatten().fold(0_f64, |most, value| most.max(value.abs()));
            assert!((30. ..75.).contains(&reach), "{mood:?}: {reach}");
            assert!(face(*mood).starts_with("<svg"));
        }
    }
}
