//! The bots' figures: ADE's own drawings (`bots-figures.ts`). A bot is one soft body in one color with two eyes, so it
//! reads at 14 px. A body is kept as its distance from the middle in every direction, which lets any body flow into any
//! other: a bot that works becomes Agent's mark, one that asks a speech bubble, one that failed a puddle (`motion`). A
//! bot's `avatar` number picks the body it has at rest and the color.

use std::f64::consts::PI;
use std::sync::LazyLock;

use gpui_kit::{Hsla, rgb};

/// The side of the drawing's box. A move may leave it for a moment.
pub const BOX: f64 = 24.;
/// Where the distances are measured from.
pub const MIDDLE: f64 = 12.;
/// One distance every 3 degrees, clockwise from the top.
pub const RAYS: usize = 120;

type Point = (f64, f64);
/// Distances from the middle to the edge.
pub type Body = [f64; RAYS];

fn turn(index: usize, of: usize) -> f64 {
    index as f64 / of as f64 * 2. * PI
}

/// An ellipse; above 2, `square` flattens its sides towards a box with round corners.
fn oval(x: f64, y: f64, width: f64, height: f64, square: f64) -> Vec<Point> {
    let bend = |value: f64| value.signum() * value.abs().powf(2. / square);
    let point = |index| {
        let at = turn(index, 72);
        (x + width * bend(at.sin()), y - height * bend(at.cos()))
    };
    (0..72).map(point).collect()
}

fn round(x: f64, y: f64, width: f64, height: f64) -> Vec<Point> {
    oval(x, y, width, height, 2.)
}

/// How far the ray at `angle` goes until it leaves the outline for good; 0 when it never meets it.
fn reach(outline: &[Point], angle: f64) -> f64 {
    let (dx, dy) = (angle.sin(), -angle.cos());
    let mut far = 0f64;
    for (index, &(ax, ay)) in outline.iter().enumerate() {
        let (bx, by) = outline[(index + 1) % outline.len()];
        let (ex, ey) = (bx - ax, by - ay);
        let cross = dx * ey - dy * ex;
        if cross.abs() < 1e-9 {
            continue;
        }
        let (px, py) = (ax - MIDDLE, ay - MIDDLE);
        let along = (px * ey - py * ex) / cross;
        let between = (px * dy - py * dx) / cross;
        if (-1e-9..=1. + 1e-9).contains(&between) {
            far = far.max(along);
        }
    }
    far
}

/// The parts as one body, its corners rounded `soft` times.
fn body(soft: usize, parts: &[Vec<Point>]) -> Body {
    let mut rays: Body = std::array::from_fn(|index| parts.iter().map(|outline| reach(outline, turn(index, RAYS))).fold(f64::MIN, f64::max));
    for _ in 0..soft {
        rays = std::array::from_fn(|index| (rays[(index + RAYS - 1) % RAYS] + 2. * rays[index] + rays[(index + 1) % RAYS]) / 4.);
    }
    rays
}

/// A body with `count` round bumps.
fn bumps(count: f64, deep: f64, wide: f64) -> Vec<Point> {
    let point = |index| {
        let at = turn(index, 180);
        let far = wide - deep + deep * (at * count).cos();
        (MIDDLE + far * at.sin(), MIDDLE - far * at.cos())
    };
    (0..180).map(point).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawing {
    Pebble,
    Ghost,
    Cat,
    Bear,
    Bunny,
    Bull,
    Sprout,
    Drop,
    Gem,
    Cloud,
    Star,
    Flower,
}

impl Drawing {
    pub const ALL: [Drawing; 12] = [
        Drawing::Pebble,
        Drawing::Ghost,
        Drawing::Cat,
        Drawing::Bear,
        Drawing::Bunny,
        Drawing::Bull,
        Drawing::Sprout,
        Drawing::Drop,
        Drawing::Gem,
        Drawing::Cloud,
        Drawing::Star,
        Drawing::Flower,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Drawing::Pebble => "pebble",
            Drawing::Ghost => "ghost",
            Drawing::Cat => "cat",
            Drawing::Bear => "bear",
            Drawing::Bunny => "bunny",
            Drawing::Bull => "bull",
            Drawing::Sprout => "sprout",
            Drawing::Drop => "drop",
            Drawing::Gem => "gem",
            Drawing::Cloud => "cloud",
            Drawing::Star => "star",
            Drawing::Flower => "flower",
        }
    }

    pub fn body(self) -> &'static Body {
        static BODIES: LazyLock<[Body; 12]> = LazyLock::new(|| Drawing::ALL.map(made));
        &BODIES[self as usize]
    }

    /// The height of the eyes, lower where something stands on the head.
    pub fn eyes(self) -> f64 {
        match self {
            Drawing::Cat => 13.,
            Drawing::Bear | Drawing::Cloud => 12.6,
            Drawing::Bunny => 14.4,
            Drawing::Bull => 13.4,
            Drawing::Sprout => 13.8,
            Drawing::Drop => 13.6,
            _ => 11.2,
        }
    }
}

fn made(drawing: Drawing) -> Body {
    match drawing {
        Drawing::Pebble => body(0, &[oval(12., 12., 10.2, 9.8, 2.5)]),
        Drawing::Ghost => {
            let feet = [5.9, 12., 18.1].map(|x| round(x, 19.6, 2.9, 2.9));
            body(1, &[&[round(12., 11.2, 9., 9.4), oval(12., 14., 9., 6., 6.)], &feet[..]].concat())
        }
        Drawing::Cat => {
            let ears = [vec![(2.4, 14.), (2.4, 1.2), (12., 7.5)], vec![(21.6, 14.), (21.6, 1.2), (12., 7.5)]];
            body(2, &[&[oval(12., 13.4, 10., 8.6, 2.6)], &ears[..]].concat())
        }
        Drawing::Bear => body(2, &[oval(12., 13.3, 9.8, 8.7, 2.3), round(4.7, 5., 3.6, 3.6), round(19.3, 5., 3.6, 3.6)]),
        Drawing::Bunny => body(1, &[oval(12., 15., 9.6, 7.2, 2.4), round(7.2, 6.2, 2.7, 6.), round(16.8, 6.2, 2.7, 6.)]),
        Drawing::Bull => {
            let horns = [vec![(4., 13.), (0.4, 2.2), (8.5, 7.)], vec![(20., 13.), (23.6, 2.2), (15.5, 7.)]];
            body(2, &[&[oval(12., 13.8, 9., 8.2, 2.7)], &horns[..]].concat())
        }
        Drawing::Sprout => body(1, &[oval(12., 14.4, 9.6, 7.7, 2.3), round(16., 3.9, 4., 2.3), vec![(10.9, 2.6), (13.2, 2.6), (13.6, 9.), (10.4, 9.)]]),
        Drawing::Drop => body(3, &[round(12., 14.4, 8.8, 7.9), vec![(3.7, 12.), (12., -0.6), (20.3, 12.)]]),
        Drawing::Gem => body(2, &[(0..6).map(|index| (12. + 11.2 * turn(index, 6).sin(), 12. - 11.2 * turn(index, 6).cos())).collect()]),
        Drawing::Cloud => body(1, &[oval(12., 15.2, 10.8, 5.8, 3.), round(9., 9.4, 5.6, 5.6), round(16., 10.8, 4.8, 4.8)]),
        Drawing::Star => body(2, &[bumps(5., 2.1, 11.4)]),
        Drawing::Flower => body(1, &std::array::from_fn::<_, 6, _>(|index| round(12. + 6.4 * turn(index, 6).sin(), 12. - 6.4 * turn(index, 6).cos(), 4.4, 4.4))),
    }
}

/// What a figure turns into for what its bot does.
pub struct Poses {
    /// The head of Agent's mark, pointing up until the pose turns it right; the mark's bars stream from behind it.
    pub mark: Body,
    pub bubble: Body,
    pub puddle: Body,
}

pub static POSES: LazyLock<Poses> = LazyLock::new(|| Poses {
    mark: body(1, &[vec![(2.6, 9.6), (12., 1.), (21.4, 9.6), (21.4, 15.6), (2.6, 15.6)]]),
    bubble: body(1, &[oval(12., 11., 10.8, 8.6, 3.4), vec![(3.4, 13.), (4.2, 23.4), (13., 18.)]]),
    puddle: body(1, &[oval(12., 16.6, 11.4, 5.4, 2.7), round(12., 14., 6.5, 5.)]),
});

/// By name, in both themes: enough contrast for the white eyes, and with a white and a near-black panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FigureColor {
    Violet,
    Pink,
    Orange,
    Purple,
    Teal,
    Red,
    Magenta,
    Blue,
    Amber,
    Green,
}

impl FigureColor {
    pub const ALL: [FigureColor; 10] = [
        FigureColor::Violet,
        FigureColor::Pink,
        FigureColor::Orange,
        FigureColor::Purple,
        FigureColor::Teal,
        FigureColor::Red,
        FigureColor::Magenta,
        FigureColor::Blue,
        FigureColor::Amber,
        FigureColor::Green,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FigureColor::Violet => "violet",
            FigureColor::Pink => "pink",
            FigureColor::Orange => "orange",
            FigureColor::Purple => "purple",
            FigureColor::Teal => "teal",
            FigureColor::Red => "red",
            FigureColor::Magenta => "magenta",
            FigureColor::Blue => "blue",
            FigureColor::Amber => "amber",
            FigureColor::Green => "green",
        }
    }

    pub fn hex(self) -> u32 {
        match self {
            FigureColor::Violet => 0x7257e8,
            FigureColor::Pink => 0xdb3f86,
            FigureColor::Orange => 0xd2602a,
            FigureColor::Purple => 0x9547cc,
            FigureColor::Teal => 0x0f8577,
            FigureColor::Red => 0xcc3b3b,
            FigureColor::Magenta => 0xb8409f,
            FigureColor::Blue => 0x2f6fe0,
            FigureColor::Amber => 0xa86f0b,
            FigureColor::Green => 0x33803f,
        }
    }

    pub fn color(self) -> Hsla {
        rgb(self.hex()).into()
    }
}

/// The drawing and color of a bot's number.
pub fn figure_of(avatar: u32) -> (Drawing, FigureColor) {
    let (number, drawings) = (avatar as usize, Drawing::ALL.len());
    (Drawing::ALL[number % drawings], FigureColor::ALL[number / drawings % FigureColor::ALL.len()])
}

/// The number of a chosen drawing and color; never 0, which lets the host pick one.
pub fn avatar_of(drawing: Drawing, color: FigureColor) -> u32 {
    let number = drawing as usize + Drawing::ALL.len() * color as usize;
    (if number == 0 { Drawing::ALL.len() * FigureColor::ALL.len() } else { number }) as u32
}

/// The bot's color, for what glows, lights up or is ringed in it.
pub fn tint(avatar: u32) -> Hsla {
    figure_of(avatar).1.color()
}

/// Where the edge of a body is in each direction.
pub fn points(rays: &Body) -> [Point; RAYS] {
    std::array::from_fn(|index| {
        let at = turn(index, RAYS);
        (MIDDLE + rays[index] * at.sin(), MIDDLE - rays[index] * at.cos())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_body_is_one_of_its_own_fills_its_box_and_can_flow_into_any_other() {
        let poses = [("mark", &POSES.mark), ("bubble", &POSES.bubble), ("puddle", &POSES.puddle)];
        let bodies: Vec<(&str, &Body)> = Drawing::ALL.iter().map(|one| (one.name(), one.body())).chain(poses).collect();
        for (index, (name, rays)) in bodies.iter().enumerate() {
            assert!(bodies[..index].iter().all(|(_, other)| other != rays), "{name}");
            assert!(rays.iter().all(|ray| *ray > 0.5), "{name} has its middle inside");
            let far = points(rays).iter().map(|(x, y)| (x - MIDDLE).abs().max((y - MIDDLE).abs())).fold(0., f64::max);
            assert!(far < 12., "{name} stays in the box");
            assert!(far > 9., "{name} fills it");
        }
    }

    #[test]
    fn both_eyes_at_rest_stand_on_the_body() {
        for one in Drawing::ALL {
            for (x, y) in [(10., one.eyes() - 3.), (18., one.eyes() - 1.), (10., one.eyes() + 3.), (17.5, one.eyes() + 2.)] {
                let (dx, dy): (f64, f64) = (x - MIDDLE, y - MIDDLE);
                let angle = (dx.atan2(-dy) + 2. * PI) % (2. * PI);
                let ray = one.body()[(angle / (2. * PI) * 120.).round() as usize % 120];
                assert!(dx.hypot(dy) < ray, "{} at {x} {y}", one.name());
            }
        }
    }

    #[test]
    fn white_eyes_stand_out_on_every_color() {
        let channel = |value: f64| if value <= 0.03928 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
        for one in FigureColor::ALL {
            let [red, green, blue] = [16, 8, 0].map(|shift| channel(f64::from(one.hex() >> shift & 0xff) / 255.));
            assert!(1.05 / (0.2126 * red + 0.7152 * green + 0.0722 * blue + 0.05) > 3., "{}", one.name());
        }
    }

    #[test]
    fn a_number_names_one_drawing_and_color_and_any_stored_number_shows_something() {
        let mut seen = std::collections::HashSet::new();
        for drawing in Drawing::ALL {
            for color in FigureColor::ALL {
                let number = avatar_of(drawing, color);
                assert!(number > 0, "0 lets the host pick one");
                assert_eq!(figure_of(number), (drawing, color));
                seen.insert(number);
            }
        }
        assert_eq!(seen.len(), 120);
        figure_of(u32::MAX);
    }
}
