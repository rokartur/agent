//! The pictures behind an empty session, drawn from formulas (`backdrop-scenes.ts`): each scene says how light a point
//! is, and an 8 by 8 ordered dither turns that into cells that are lit or not. No image ships with the app, and any
//! size and shape of a pane gets a picture made for it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scene {
    Horizon,
    Eclipse,
    Aurora,
    Galaxy,
    Nebula,
    Hole,
    Rings,
    Storm,
    Moon,
    Comet,
    Sea,
    Peaks,
    Dunes,
    Forest,
    Silk,
}

impl Scene {
    /// In the order the settings show them.
    pub const ALL: [Scene; 15] = [
        Scene::Horizon,
        Scene::Eclipse,
        Scene::Aurora,
        Scene::Galaxy,
        Scene::Nebula,
        Scene::Hole,
        Scene::Rings,
        Scene::Storm,
        Scene::Moon,
        Scene::Comet,
        Scene::Sea,
        Scene::Peaks,
        Scene::Dunes,
        Scene::Forest,
        Scene::Silk,
    ];

    pub fn id(self) -> &'static str {
        self.words().0
    }

    pub fn name(self) -> &'static str {
        self.words().1
    }

    pub fn from_id(id: &str) -> Option<Scene> {
        Scene::ALL.into_iter().find(|scene| scene.id() == id)
    }

    fn words(self) -> (&'static str, &'static str) {
        match self {
            Scene::Horizon => ("horizon", "Horizon"),
            Scene::Eclipse => ("eclipse", "Eclipse"),
            Scene::Aurora => ("aurora", "Aurora"),
            Scene::Galaxy => ("galaxy", "Galaxy"),
            Scene::Nebula => ("nebula", "Nebula"),
            Scene::Hole => ("hole", "Black hole"),
            Scene::Rings => ("rings", "Rings"),
            Scene::Storm => ("storm", "Storm"),
            Scene::Moon => ("moon", "Moon"),
            Scene::Comet => ("comet", "Comet"),
            Scene::Sea => ("sea", "Moonrise"),
            Scene::Peaks => ("peaks", "Peaks"),
            Scene::Dunes => ("dunes", "Dunes"),
            Scene::Forest => ("forest", "Forest"),
            Scene::Silk => ("silk", "Silk"),
        }
    }

    /// The picture for a pane `half` heights wide on each side of its middle, how many of ten thousand cells of an
    /// unlit sky are stars, and where the sky ends from the top.
    fn picture(self, half: f64) -> (Light, f64, f64) {
        match self {
            Scene::Horizon => (horizon(half), 1.3, 0.62),
            Scene::Eclipse => (eclipse(half), 2.2, 1.),
            Scene::Aurora => (aurora(half), 1.6, 0.6),
            Scene::Galaxy => (galaxy(half), 3.2, 1.),
            Scene::Nebula => (nebula(half), 2.6, 1.),
            Scene::Hole => (hole(half), 2.4, 1.),
            Scene::Rings => (rings(half), 2., 1.),
            Scene::Storm => (storm(half), 1.6, 0.7),
            Scene::Moon => (moon(half), 2., 1.),
            Scene::Comet => (comet(half), 2.6, 1.),
            Scene::Sea => (sea(half), 1.2, 0.5),
            Scene::Peaks => (peaks(half), 1.6, 0.45),
            Scene::Dunes => (dunes(half), 1., 0.4),
            Scene::Forest => (forest(half), 0., 1.),
            Scene::Silk => (silk(half), 0., 1.),
        }
    }
}

/// How light a point is, from 0 up; 1 and more is solid, and less than 0 is open sky, where a star can be. `x` runs
/// from 0 in the middle, `y` from 0 at the top to 1; over a narrow pane it starts below 0.
type Light = Box<dyn Fn(f64, f64) -> f64>;

// ---- noise ----

const LATTICE: usize = 256;

/// A fixed shuffle of random values: the same scene is the same picture on every device and at every start.
static VALUES: LazyLock<Vec<f64>> = LazyLock::new(|| {
    let mut seed: u32 = 0x2f6e2b1;
    let next = || {
        seed = seed.wrapping_add(0x6d2b_79f5);
        let mut mixed = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
        mixed = mixed.wrapping_add((mixed ^ (mixed >> 7)).wrapping_mul(61 | mixed)) ^ mixed;
        // Kept as the web keeps them, in 32 bits.
        f64::from((f64::from(mixed ^ (mixed >> 14)) / 4_294_967_296.) as f32)
    };
    std::iter::repeat_with(next).take(LATTICE * LATTICE).collect()
});

fn value_at(column: i64, row: i64) -> f64 {
    let wrap = |at: i64| at.rem_euclid(LATTICE as i64) as usize;
    VALUES[wrap(row) * LATTICE + wrap(column)]
}

/// Smooth noise from 0 to 1, about one bump to a unit.
fn noise(x: f64, y: f64) -> f64 {
    let (column, row) = (x.floor(), y.floor());
    let (dx, dy) = (x - column, y - row);
    let (u, v) = (dx * dx * (3. - 2. * dx), dy * dy * (3. - 2. * dy));
    let (column, row) = (column as i64, row as i64);
    let top = value_at(column, row) * (1. - u) + value_at(column + 1, row) * u;
    let bottom = value_at(column, row + 1) * (1. - u) + value_at(column + 1, row + 1) * u;
    top * (1. - v) + bottom * v
}

/// Noise with detail at `octaves` sizes, from 0 to 1.
fn cloud(mut x: f64, mut y: f64, octaves: u32) -> f64 {
    let (mut sum, mut size, mut all) = (0., 0.5, 0.);
    for _ in 0..octaves {
        sum += noise(x, y) * size;
        all += size;
        size *= 0.5;
        // Turned a little each time, so the lattice does not show.
        let turned = x * 1.6 - y * 1.2;
        y = x * 1.2 + y * 1.6 + 17.3;
        x = turned + 9.1;
    }
    sum / all
}

/// Noise with sharp crests, from 0 to 1.
fn crests(mut x: f64, octaves: u32, row: f64) -> f64 {
    let (mut sum, mut size, mut all) = (0., 0.5, 0.);
    for octave in 0..octaves {
        sum += (1. - (noise(x, row + f64::from(octave) * 7.7) * 2. - 1.).abs()) * size;
        all += size;
        size *= 0.5;
        x = x * 2.1 + 5.3;
    }
    sum / all
}

fn clamp(value: f64) -> f64 {
    value.clamp(0., 1.)
}

/// 0 up to `from`, 1 from `to` on, and smooth between; `from` may be the larger one.
fn step(from: f64, to: f64, value: f64) -> f64 {
    let part = clamp((value - from) / (to - from));
    part * part * (3. - 2. * part)
}

fn bell(value: f64, width: f64) -> f64 {
    (-(value * value) / (width * width)).exp()
}

/// `of`, worked out once for each `x`: a ridge is the same all the way down a picture.
fn once(of: impl Fn(f64) -> f64) -> impl Fn(f64) -> f64 {
    let known: RefCell<HashMap<u64, f64>> = RefCell::default();
    move |x| *known.borrow_mut().entry(x.to_bits()).or_insert_with(|| of(x))
}

// ---- scenes ----
// What each picture is about stands at the sides, mostly the right one: the middle holds the composer, and is dimmed.

fn horizon(half: f64) -> Light {
    // The limb rises by the same part of the height whatever the width, so the arc always shows.
    let rise = 0.17;
    let radius = (half * half + rise * rise) / (2. * rise);
    let top = 0.655;
    let sun_x = half * 0.7;
    let sun_y = top + radius - (radius * radius - sun_x * sun_x).sqrt();
    Box::new(move |x, y| {
        let dy = y - top - radius;
        let above = x.hypot(dy) - radius;
        let to_sun = x.atan2(-dy) * radius - sun_x;
        let sun = ((x - sun_x) * 0.8).hypot((y - sun_y) * 1.15);
        let near = (-to_sun.abs() / (half * 0.4)).exp();
        let bloom = 1.7 * bell(sun, 0.043) + 0.5 * (-sun / 0.07).exp() + 0.2 * (-sun / 0.3).exp();
        if above >= 0. {
            let air = 0.3 * (-above / 0.085).exp() + 0.18 * (-above / 0.024).exp();
            return air * (0.45 + 0.85 * near) + 0.6 * near * bell(above, 0.011) + bloom - 0.035;
        }
        let depth = -above;
        // Clouds drawn out along the limb: bright where the sun grazes them, a haze of dots farther off.
        let streak = cloud(to_sun * 1.7 + 4.4, depth * 30. - to_sun * 0.9, 5);
        let bands = step(0.4, 0.62, streak);
        let grazed = step(-0.22, 0.1, to_sun + depth * 1.1) * (-to_sun.abs() / (half * 0.62)).exp();
        let haze = step(0.42, 0.72, cloud(x * 2.3 + 11.4, y * 5.2 + 0.6, 4));
        0.5 * (-depth / 0.014).exp() * (0.35 + near)
            + bands * grazed * 1.55 * (-depth / 0.085).exp()
            + bands * 0.2 * (-depth / 0.2).exp()
            + 0.24 * haze * (-depth / 0.26).exp()
            + 0.045
            + bloom * (0.35 + 0.65 * bands)
    })
}

fn eclipse(half: f64) -> Light {
    let (cx, cy, radius) = (half * 0.62, 0.5, 0.185);
    Box::new(move |x, y| {
        let (dx, dy) = (x - cx, y - cy);
        let far = dx.hypot(dy);
        let out = far - radius;
        if out < -0.004 {
            return 0.;
        }
        let (ux, uy) = (dx / far, dy / far);
        // Streamers: noise around the disc, longest along one axis as the sun's own field draws them.
        let rays = cloud(ux * 3.1 + 7., uy * 3.1 + far * 0.7, 4);
        let fine = cloud(ux * 11. + 3., uy * 11. + far * 0.4, 3);
        let reach = 0.075 + 0.26 * step(0.32, 0.72, rays) + 0.07 * (ux * 0.94 - uy * 0.34).abs();
        let corona = (-out / reach).exp() * (0.42 + 0.55 * fine);
        let ring = 1.15 * (-out / 0.011).exp();
        let bead = (dx - radius * 0.72).hypot(dy + radius * 0.7);
        ring + corona * 0.92 + 1.5 * bell(bead, 0.03) + 0.45 * (-bead / 0.06).exp() - 0.03
    })
}

fn aurora(half: f64) -> Light {
    let curtain = |x: f64, y: f64, row: f64, base: f64, tall: f64| {
        let sway = (cloud(x * 1.05 + row * 13., row * 3.1, 2) - 0.5) * 0.5 + (x * 2.3 + row * 2.2).sin() * 0.07;
        let up = base + sway - y;
        let rays = step(0.25, 0.8, cloud(x * 10. + row * 31. - up * 1.2, row * 5., 3));
        let lit = if up > 0. { (-up / (tall * (0.45 + rays))).exp() * step(-0.01, 0.05, up) } else { 0. };
        let drift = step(0.24, 0.7, noise(x * 1.5 + row * 5.7, row));
        lit * (0.28 + rays) * drift
    };
    let ridge = once(move |x| 0.94 - 0.16 * crests(x * 1.1 + 3.4, 6, 2.5) + 0.04 * ((x / half) * 2.4).cos());
    Box::new(move |x, y| {
        if y > ridge(x) {
            return 0.;
        }
        let side = 0.5 + 0.6 * step(0.1, 0.8, x.abs() / half);
        side * (0.95 * curtain(x, y, 1., 0.68, 0.19) + 0.6 * curtain(x, y, 2., 0.44, 0.13) + 0.5 * curtain(x, y, 4., 0.56, 0.24)) + 0.2 * step(0.45, 1., y) - 0.03
    })
}

fn galaxy(half: f64) -> Light {
    let (cx, cy) = (half * 0.56, 0.56);
    let (sin, cos) = (-0.42f64).sin_cos();
    Box::new(move |x, y| {
        let (dx, dy) = (x - cx, y - cy);
        let px = dx * cos - dy * sin;
        let py = (dx * sin + dy * cos) / 0.42;
        let far = px.hypot(py);
        let angle = py.atan2(px);
        let wound = angle * 2. - (far + 0.02).ln() * 5.4;
        let arm = 0.5 + 0.5 * wound.cos();
        let dust = cloud(px * 6.5 + 20., py * 6.5 + 8., 5);
        let arms = arm.powf(1.25) * step(0.2, 0.66, dust + arm * 0.14);
        let disc = (-far / 0.38).exp();
        // Halves go up, as JavaScript rounds them.
        let turns = ((wound - 2.1) / (PI * 2.) + 0.5).floor();
        let lane = 1. - 0.55 * bell(wound - turns * PI * 2. - 2.1, 0.5);
        let core = 1.3 * bell(px.hypot(py * 0.62), 0.045) + 0.6 * (-px.hypot(py * 0.7) / 0.08).exp();
        arms * disc * 1.45 * lane + 0.2 * disc + core - 0.05
    })
}

fn nebula(half: f64) -> Light {
    Box::new(move |x, y| {
        let qx = cloud(x * 1.6 + 4.3, y * 1.6 + 1.1, 3) - 0.5;
        let qy = cloud(x * 1.6 + 8.7, y * 1.6 + 6.2, 3) - 0.5;
        let gas = cloud(x * 2.1 + qx * 3.4 + 2.6, y * 2.1 + qy * 3.4 + 12.4, 5);
        let thread = 1. - (cloud(x * 2.6 + qy * 4.2 + 5., y * 2.6 + qx * 4.2 + 3., 4) * 2. - 1.).abs();
        // A band of gas crosses from the lower left to the upper right.
        let band = bell(y - 0.58 + (x / half) * 0.2 + qx * 0.5, 0.36);
        let body = step(0.36, 0.78, gas) * (0.3 + 0.62 * band);
        let star = (x - half * 0.68).hypot(y - 0.4);
        let spikes = bell((x - half * 0.68).abs() * (y - 0.4).abs(), 0.00045) * (-star / 0.03).exp();
        body * (0.24 + 0.62 * thread.powi(5)) * (0.45 + 0.75 * band) + 1.5 * bell(star, 0.013) + 0.42 * (-star / 0.09).exp() + spikes - 0.035
    })
}

fn rings(half: f64) -> Light {
    let (cx, cy, radius, flat) = (half * 0.56, 0.58, 0.205, 0.27);
    let (sin, cos) = 0.36f64.sin_cos();
    Box::new(move |x, y| {
        let (dx, dy) = (x - cx, y - cy);
        let px = dx * cos + dy * sin;
        let py = -dx * sin + dy * cos;
        let far = dx.hypot(dy) / radius;
        let wide = px.hypot(py / flat) / radius;
        let mut ring = 0.;
        if wide > 1.24 && wide < 2.3 {
            let grooves = 0.55 + 0.45 * noise(wide * 26., 3.3) + 0.2 * noise(wide * 70., 8.1);
            let gap = 1. - 0.93 * bell(wide - 1.93, 0.035);
            let edges = step(1.24, 1.42, wide) * step(2.3, 2.24, wide);
            ring = edges * gap * grooves * if wide > 1.93 { 0.62 } else { 0.86 };
            // The planet's shadow falls across the far side of the rings.
            if (px * 0.86 + py * 0.5).abs() < radius * 0.94 && px > 0. && py < 0. {
                ring *= 0.12;
            }
        }
        if far < 1. {
            let nz = (1. - far * far).sqrt();
            let lit = clamp((-dx * 0.66 - dy * 0.42) / radius + nz * 0.55);
            let belt = 0.7 + 0.42 * noise(py * 26. + px * px * 9., 1.7) + 0.12 * (cloud(px * 9., py * 40., 3) - 0.5);
            let cast = 1. - 0.72 * bell((py - flat * radius * 0.35) / radius + (px * px) / (radius * radius) / 5., 0.07);
            let globe = lit.powf(0.9) * belt * cast + 0.02;
            return if py > 0. && ring > 0. { ring.max(globe * 0.25) } else { globe };
        }
        ring + 0.16 * (-(far - 1.) / 0.35).exp() - 0.03
    })
}

fn moon(half: f64) -> Light {
    let (cx, cy, radius) = (half * 0.66, 0.62, 0.4);
    // Where the craters are: a crater to a cell of a loose grid, as wide as chance has it.
    let pits = |u: f64, v: f64, grid: f64, row: i64| {
        let (column, line) = ((u * grid).floor() as i64, (v * grid).floor() as i64);
        let mut sum = 0.;
        for l in line - 1..=line + 1 {
            for c in column - 1..=column + 1 {
                let size = 0.12 + 0.3 * value_at(c * 3 + row, l * 5 + 7);
                if value_at(c * 7 + 1, l * 3 + row) < 0.42 {
                    continue;
                }
                let ox = u * grid - c as f64 - 0.2 - 0.6 * value_at(c + row, l + 31);
                let oy = v * grid - l as f64 - 0.2 - 0.6 * value_at(c + 53, l + row);
                let far = ox.hypot(oy) / size;
                if far > 1.35 {
                    continue;
                }
                // The wall towards the light is dark and the one across from it is bright.
                let slope = (ox * 0.8 + oy * 0.6) / size;
                sum += if far < 1. { slope * step(1.05, 0.72, far) * 0.75 - 0.06 } else { 0.2 * step(1.35, 1., far) };
            }
        }
        sum
    };
    Box::new(move |x, y| {
        // Seen in a mirror: the lit side is the one away from the composer.
        let (dx, dy) = ((cx - x) / radius, (y - cy) / radius);
        let far = dx.hypot(dy);
        if far >= 1. {
            return 0.2 * (-(far - 1.) / 0.16).exp() * step(1.2, -0.9, dx + dy * 0.5) - 0.02;
        }
        let nz = (1. - far * far).sqrt();
        let u = dx / (0.55 + 0.45 * nz) + 3.;
        let v = dy / (0.55 + 0.45 * nz) + 3.;
        let day = -dx * 0.86 - dy * 0.32 + nz * 0.1;
        let seas = 1. - 0.5 * step(0.5, 0.68, cloud(u * 1.6 + 2., v * 1.6, 4));
        let relief = pits(u, v, 3.2, 11) + 0.75 * pits(u, v, 7.4, 23) + 0.45 * pits(u, v, 15., 5);
        let lit = clamp(day * 1.05 + 0.08);
        lit.powf(0.7) * (seas * 0.95 + relief * (0.9 - lit * 0.4)) + 0.022 * step(0.35, 0.65, cloud(u * 3., v * 3., 3))
    })
}

fn dunes(half: f64) -> Light {
    // From the farthest to the nearest: where the top is, how wide and tall the dune, how far its crest swings, and how
    // light it is.
    const DUNES: [[f64; 6]; 5] = [
        [-0.35, 0.52, 0.9, 0.1, 0.5, 0.34],
        [0.72, 0.47, 0.62, 0.18, -0.55, 0.5],
        [-0.78, 0.56, 0.55, 0.22, 0.7, 0.72],
        [0.5, 0.68, 0.8, 0.24, 0.62, 0.95],
        [-0.4, 0.86, 0.75, 0.2, 0.8, 1.1],
    ];
    let sun_x = -half * 0.62;
    Box::new(move |x, y| {
        let far = (x - sun_x).hypot(y - 0.22);
        let mut light = if far < 0.05 { 1.3 } else { 0.4 * (-(far - 0.05) / 0.09).exp() + 0.16 * step(0.05, 0.6, y) - 0.035 };
        for (at, [top_x, top_y, wide, tall, lean, tone]) in DUNES.into_iter().enumerate() {
            let at = at as f64;
            let off = x - top_x * half;
            let flank = off.abs() / wide;
            let deep = y - top_y - tall * ((1. + flank * flank * 5.).powf(0.5) - 1.) * 0.95;
            if deep < 0. {
                continue;
            }
            // The crest winds down from the top: the side of the sun is lit, and the other falls away into shadow.
            let crest = deep * lean * 1.15 + 0.06 * (deep * 12. + at * 1.7).sin() * step(0., 0.16, deep);
            let side = crest - off;
            let wind = cloud(x * 2.4 + at * 9., y * 5., 3);
            let ripples = 0.5 + 0.5 * (deep * 150. + off * 26. + wind * 16.).sin();
            let lit = step(-0.004, 0.012, side);
            let sunward = 0.4 + 0.4 * (-side.abs() / 0.16).exp() + 0.14 * ripples + 0.24 * (wind - 0.5);
            let shade = 0.05 + 0.09 * step(0.02, 0.4, deep) + 0.05 * (wind - 0.5);
            light = tone * (lit * sunward * (-deep / 0.62).exp() + (1. - lit) * shade) + 0.02;
        }
        light
    })
}

fn peaks(half: f64) -> Light {
    // Ranges one behind the other: each is dark at its ridge and sinks into the mist that lies before the next. Where
    // it stands, how tall and wide it is, the row of its noise, how light its rock and its mist are.
    const RANGES: [[f64; 6]; 4] =
        [[0.56, 0.24, 1.9, 3.4, 0.2, 0.46], [0.68, 0.3, 1.5, 12.9, 0.11, 0.36], [0.82, 0.36, 1.15, 7.1, 0.045, 0.24], [1., 0.4, 0.9, 21.7, 0., 0.09]];
    let ridges = RANGES.map(|[base, tall, wide, row, ..]| {
        once(move |x| base - tall * (crests(x * wide + row * 5.1, 6, row).powf(1.7) - 0.3) * (0.7 + 0.6 * step(0.1, 0.9, x.abs() / half)))
    });
    let (moon_x, moon_y) = (half * 0.66, 0.27);
    Box::new(move |x, y| {
        let far = (x - moon_x).hypot(y - moon_y);
        let veil = step(0.45, 0.75, cloud(x * 1.3 + 3., y * 9., 4));
        let mut light = if far < 0.085 {
            1.2 - 0.55 * step(0.48, 0.7, cloud(x * 17. + 1.7, y * 17. + 8., 4))
        } else {
            0.5 * (-(far - 0.085) / 0.06).exp() + 0.2 * (-far / 0.4).exp() + 0.3 * veil * (-far / 0.5).exp() + 0.16 * step(0.2, 0.7, y) - 0.035
        };
        let glow = 0.55 + 0.75 * (-(x - moon_x).abs() / (half * 0.6)).exp();
        for ([.., row, rock, mist], ridge) in RANGES.iter().zip(&ridges) {
            let deep = y - ridge(x);
            if deep < 0. {
                continue;
            }
            let drift = 0.65 + 0.7 * cloud(x * 1.5 + row, y * 6., 3);
            light = (rock + mist * step(0.015, 0.24, deep) * drift + 0.22 * bell(deep, 0.0035) * (rock + 0.25)) * glow;
        }
        light
    })
}

fn sea(half: f64) -> Light {
    let (line, cx, cy) = (0.6, half * 0.7, 0.44);
    Box::new(move |x, y| {
        let far = (x - cx).hypot(y - cy);
        if y < line {
            if far < 0.115 {
                return 1.25 - 0.55 * step(0.5, 0.7, cloud(x * 13., y * 13., 3));
            }
            let strata = step(0.5, 0.78, cloud(x * 1.5 + 6., y * 13., 4));
            return 0.55 * (-(far - 0.115) / 0.06).exp()
                + 0.16 * (-(far - 0.115) / 0.26).exp()
                + strata * (0.1 + 0.5 * (-far / 0.34).exp()) * step(0.1, 0.5, y)
                + 0.12 * ((y - line) / 0.05).exp()
                - 0.03;
        }
        let deep = y - line;
        // Nearer water has larger waves: noise laid out in perspective.
        let away = 0.09 / (deep + 0.022);
        let swell = cloud((x - cx) * away * 7. + 3., away * 22., 4);
        let chop = cloud((x - cx) * away * 26., away * 62. + 5., 2);
        let path = bell(x - cx + (swell - 0.5) * 0.16, 0.075 + deep * 0.42);
        let glint = step(0.42, 0.72, swell * 0.6 + chop * 0.4);
        path * (0.16 + 1.25 * glint) + 0.17 * glint + 0.05 * swell + 0.35 * bell(deep, 0.004) * path
    })
}

fn hole(half: f64) -> Light {
    // `flat` is how flat we see the disc.
    let (cx, cy, radius, flat) = (half * 0.58, 0.55, 0.14, 0.16);
    let (sin, cos) = (-0.2f64).sin_cos();
    Box::new(move |x, y| {
        let dx = (x - cx) * cos - (y - cy) * sin;
        let dy = (x - cx) * sin + (y - cy) * cos;
        let far = dx.hypot(dy) / radius;
        // The side of the disc that turns towards us is the brighter one.
        let beam = 1. - 0.5 * clamp((dx / radius) * 0.22 + 0.5) + 0.12;
        let wide = dx.hypot(dy / flat) / radius;
        let swirl = cloud(wide * 4.2, (dy / flat).atan2(dx) * 1.1 + wide * 0.5 + 9., 3);
        let front = if wide > 1.22 { (-(wide - 1.22) / 1.15).exp() * (0.5 + 1.05 * step(0.3, 0.7, swirl)) * step(1.2, 1.4, wide) } else { 0. };
        // Light of the far side of the disc, bent over and under the hole.
        let arch = if far > 1.05 { (-(far - 1.05) / 0.3).exp() * (0.55 + 0.75 * step(0.3, 0.7, cloud(far * 9., dy.atan2(dx) * 1.6 + 4., 3))) } else { 0. };
        let photon = 1.2 * bell(far - 1.06, 0.035);
        let behind = if far < 1.02 && dy < 0. { 0. } else { 1. };
        if far < 1. && front * behind == 0. {
            return 0.;
        }
        let outside = if far > 1. { 1. } else { 0. };
        let glow = 0.24 * (-(far - 1.).max(0.) / 1.5).exp() * outside;
        (front * 1.35 * behind + (arch * if dy < 0. { 0.95 } else { 0.5 } + photon) * outside) * beam + glow - 0.03
    })
}

fn comet(half: f64) -> Light {
    let (hx, hy) = (half * 0.7, 0.68);
    let (sin, cos) = (-0.46f64).atan2(-half * 1.35).sin_cos();
    Box::new(move |x, y| {
        let (dx, dy) = (x - hx, y - hy);
        let along = dx * cos + dy * sin;
        let across = -dx * sin + dy * cos;
        let far = dx.hypot(dy);
        let head = 1.7 * bell(far, 0.03) + 0.55 * (-far / 0.05).exp();
        if along <= 0. {
            return head + 0.12 * (-far / 0.13).exp() - 0.03;
        }
        let wide = 0.02 + along * 0.13;
        let strands = cloud(along * 1.4 + 2., (across / wide) * 3.4 + 7., 4);
        let dust = bell(across - along * 0.05 - along * along * 0.07, wide) * (-along / (half * 0.72)).exp();
        let ion = bell(across + along * 0.055, 0.006 + along * 0.02) * (-along / (half * 0.95)).exp();
        head + dust * (0.4 + 1.05 * step(0.3, 0.75, strands)) * step(-0.02, 0.05, along) + ion * (0.35 + 0.5 * strands) + 0.12 * (-far / 0.13).exp() - 0.03
    })
}

fn silk(half: f64) -> Light {
    Box::new(move |x, y| {
        let across = x.abs() / half;
        let bend = 0.34 * (x * 1.25 + 0.5).sin() + 0.15 * (x * 2.9 + y * 2.1 + 1.3).sin() + 0.85 * (cloud(x * 0.9 + 3., y * 0.9 + 2., 2) - 0.5);
        let at = (y * 1.05 + bend) * 5.2;
        let row = at.floor();
        let fold = at - row;
        // Each fold swells towards its edge and drops off there onto the next one.
        let sheen = fold.powf(2.1) * step(1., 0.955, fold);
        let thread = 0.5 + 0.5 * (fold * 46. + row * 2.).sin();
        let gloss = step(0.28, 0.74, noise(x * 1.7 + row * 5.3, row * 3.1));
        let low = step(-0.1, 0.85, y + across * 0.25);
        (sheen * (0.3 + 0.8 * gloss) + 0.05 * thread * fold) * low * (0.6 + 0.4 * across)
    })
}

fn storm(half: f64) -> Light {
    // A gas giant from close by: its limb crosses the lower part, and its belts run along it.
    let radius = 1.5 + half * 0.5;
    let (cx, cy) = (half * 0.34, 0.42 + radius);
    let (spot_x, spot_y) = (half * 0.66, 0.76);
    Box::new(move |x, y| {
        let above = (x - cx).hypot(y - cy) - radius;
        if above > 0. {
            return 0.3 * (-above / 0.022).exp() + 0.1 * (-above / 0.1).exp() - 0.03;
        }
        let depth = -above;
        let (sx, sy) = ((x - spot_x) / 0.2, (y - spot_y) / 0.082);
        let spot = sx.hypot(sy);
        let pull = (-spot * spot * 0.55).exp();
        // The belts part around the storm and curl into it.
        let lift = depth + 0.085 * (sy * 1.4).tanh() * -(-(sx * sx) * 0.7 - sy * sy * 0.28).exp();
        let curl = cloud(x * 3.2 + pull * sy * 2.2, lift * 13. - pull * sx * 1.6, 4) - 0.5;
        let fine = cloud(x * 5.5 + 20., lift * 46. + curl * 7., 3);
        let belts = 0.5 + 0.5 * (lift * 34. + curl * 5.2 + 0.7).sin();
        let swirl = 0.5 + 0.5 * (spot * 8.5 - sy.atan2(sx) + curl * 3.).sin();
        let face = belts * 0.6 + fine * 0.55 - 0.12;
        let eye = step(1.25, 0.9, spot);
        let day = 0.3 + 0.75 * step(-half * 0.8, half * 1.05, x);
        let rim = 0.45 * (-depth / 0.008).exp();
        ((face * (1. - eye) + eye * (0.38 + 0.6 * swirl)) * step(0., 0.05, depth) * 0.86 + rim) * day
    })
}

/// A row of pines of the forest.
struct Pines {
    base: f64,
    tall: f64,
    grid: f64,
    tone: f64,
    mist: f64,
    row: i64,
}

impl Pines {
    fn cover(&self, half: f64, x: f64, y: f64) -> bool {
        let row = self.row as f64;
        let at = (x * self.grid).floor() as i64;
        (at - 1..=at + 1).any(|next| {
            let chance = value_at(next * 3 + self.row, self.row * 5);
            let middle = (next as f64 + 0.5 + (value_at(next + 91, self.row) - 0.5) * 0.7) / self.grid;
            let ground = self.base + (noise(x * 2.2 + row * 9., row) - 0.5) * 0.2;
            let edge = 0.75 + 0.45 * step(0., 1., middle.abs() / half);
            let tip = ground - self.tall * (0.5 + 0.65 * chance) * edge;
            let down = y - tip;
            let boughs = ((down * self.grid * 1.9) % 1.) * 0.36 + 0.7;
            down >= 0. && ((x - middle).abs() < down * 0.23 * boughs + 0.001 || y > ground)
        })
    }
}

fn forest(half: f64) -> Light {
    // Row behind row, each darker than the one behind it and sinking into the mist before it.
    const ROWS: [Pines; 4] = [
        Pines { base: 0.68, tall: 0.15, grid: 17., tone: 0.2, mist: 0.34, row: 3 },
        Pines { base: 0.8, tall: 0.22, grid: 11., tone: 0.1, mist: 0.3, row: 8 },
        Pines { base: 0.94, tall: 0.32, grid: 7., tone: 0.03, mist: 0.2, row: 11 },
        Pines { base: 1.16, tall: 0.48, grid: 4.6, tone: 0., mist: 0., row: 14 },
    ];
    let sun_x = half * 0.64;
    Box::new(move |x, y| {
        let far = (x - sun_x).hypot(y - 0.36);
        let shafts = step(0.42, 0.7, cloud((y - 0.36).atan2(x - sun_x) * 4.2 + 6., 2.5, 3));
        let glow = if far < 0.075 { 1.4 } else { 0.6 * (-(far - 0.075) / 0.085).exp() + 0.3 * (-far / 0.42).exp() * (0.6 + 0.8 * shafts) };
        let mist = 0.2 * step(0.35, 0.85, y) * (0.5 + cloud(x * 1.7, y * 6. + 3., 4));
        let drift = 0.5 + cloud(x * 2.1 + 9., y * 7., 3);
        match ROWS.iter().rev().find(|row| row.cover(half, x, y)) {
            Some(row) => (row.tone + row.mist * step(row.base - row.tall * 0.7, row.base + 0.05, y) * drift) * (0.5 + 0.9 * (-far / 0.4).exp()),
            None => glow + mist - 0.03,
        }
    })
}

// ---- dither ----

const GRID: usize = 8;

/// The 8 by 8 Bayer matrix, as the light a cell needs before it is lit.
const THRESHOLDS: [f64; GRID * GRID] = {
    let mut thresholds = [0.; GRID * GRID];
    let mut at = 0;
    while at < GRID * GRID {
        let (x, y) = (at % GRID, at / GRID);
        let (mut rank, mut bit) = (0, 0);
        while bit < 3 {
            let (right, down) = ((x >> bit) & 1, (y >> bit) & 1);
            rank = rank * 4 + (right ^ down) * 2 + down;
            bit += 1;
        }
        thresholds[at] = (rank as f64 + 0.5) / (GRID * GRID) as f64;
        at += 1;
    }
    thresholds
};

/// How strong the faintest lit cell is, and a star. A cell gets stronger with the light, up to solid.
const FAINT: f64 = 118.;
/// A pane narrower than this for its height has the picture at its foot, this wide for its height, under more sky.
const NARROWEST: f64 = 1.3;
/// Light is worked out at every `COARSE`th cell and drawn out between: the dither hides the difference.
const COARSE: usize = 2;

/// The picture in `columns` by `rows` cells: for each cell, row by row, how opaque it is painted, 0 for the ones that
/// are not lit. One the size of a large display takes a tenth of a second or more.
pub fn draw(scene: Scene, columns: usize, rows: usize) -> Vec<u8> {
    let mut cells = vec![0; columns * rows];
    if cells.is_empty() {
        return cells;
    }
    let tall = (rows as f64).min(columns as f64 / NARROWEST);
    let height = |row: usize| 1. - (rows as f64 - row as f64 - 0.5) / tall;
    let (light, stars, sky) = scene.picture(columns as f64 / tall / 2.);
    let wide = columns.div_ceil(COARSE) + 1;
    let line = |row: usize| -> Vec<f64> {
        let y = height(row);
        // In 32 bits, as the web keeps them between.
        (0..wide).map(|at| f64::from(light(((at * COARSE) as f64 + 0.5 - columns as f64 / 2.) / tall, y) as f32)).collect()
    };
    // Two lines of the coarse grid at a time: the one above the cells being drawn, and the one below.
    let (mut above, mut below) = (Vec::new(), line(0));
    for row in 0..rows {
        let open = height(row) < sky;
        let between = (row % COARSE) as f64 / COARSE as f64;
        if row % COARSE == 0 {
            above = std::mem::replace(&mut below, line(row + COARSE));
        }
        for column in 0..columns {
            let at = column / COARSE;
            let part = (column % COARSE) as f64 / COARSE as f64;
            let top = above[at] * (1. - part) + above[at + 1] * part;
            let bottom = below[at] * (1. - part) + below[at + 1] * part;
            let level = top * (1. - between) + bottom * between;
            if level > THRESHOLDS[(row % GRID) * GRID + column % GRID] {
                cells[row * columns + column] = (FAINT + (255. - FAINT) * step(0.3, 1., level)).round() as u8;
            } else if open && level < 0. && value_at((column * 7 + (row >> 5) * 3) as i64, (row * 13 + (column >> 5)) as i64) < stars / 10_000. {
                cells[row * columns + column] = FAINT as u8 + 60;
            }
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_mostly_dark_at_every_shape_of_a_pane() {
        for scene in Scene::ALL {
            // A preview, a window, a narrow side pane, and a wide and low one.
            for (columns, rows) in [(146, 88), (560, 340), (180, 420), (900, 200)] {
                let cells = draw(scene, columns, rows);
                let lit = cells.iter().filter(|cell| **cell > 0).count() as f64 / cells.len() as f64;
                assert!(cells.len() == columns * rows && lit > 0.01 && lit < 0.45, "{scene:?} {columns} {rows}: {lit}");
                assert!(cells.iter().all(|cell| *cell == 0 || *cell >= 118), "{scene:?}");
            }
        }
    }

    /// How many cells the web's own pictures light and what they add up to, so a formula that was copied wrong shows. A
    /// few cells may fall on the other side of a threshold with another `exp`, so the bytes are not compared.
    #[test]
    fn the_pictures_are_the_web_s() {
        #[rustfmt::skip]
        let web: [(Scene, i64, i64); 15] = [
            (Scene::Horizon, 2228, 313268), (Scene::Eclipse, 3045, 452488), (Scene::Aurora, 2552, 324222), (Scene::Galaxy, 2074, 306466), (Scene::Nebula, 4071, 569526),
            (Scene::Hole, 1753, 285810), (Scene::Rings, 1495, 267609), (Scene::Storm, 3394, 461329), (Scene::Moon, 1807, 301388), (Scene::Comet, 1197, 183144),
            (Scene::Sea, 3120, 515123), (Scene::Peaks, 3259, 434458), (Scene::Dunes, 3726, 516175), (Scene::Forest, 3259, 445128), (Scene::Silk, 2822, 361929),
        ];
        for (scene, lit, sum) in web {
            let cells = draw(scene, 200, 120);
            let (count, light) = (cells.iter().filter(|cell| **cell > 0).count() as i64, cells.iter().map(|cell| i64::from(*cell)).sum::<i64>());
            assert!((count - lit).abs() <= 3 && (light - sum).abs() <= 800, "{scene:?}: {count} {light}, on the web {lit} {sum}");
        }
    }

    #[test]
    fn the_sun_stands_to_the_right_of_the_composer() {
        let cells = draw(Scene::Horizon, 560, 340);
        let light = |from: f64, to: f64| cells.iter().enumerate().filter(|(at, _)| (from..to).contains(&((at % 560) as f64 / 560.))).map(|(_, cell)| f64::from(*cell)).sum::<f64>();
        assert!(light(0.72, 1.) > 2. * light(0., 0.28));
    }

    #[test]
    fn a_narrow_pane_has_the_picture_of_a_wide_one_at_its_foot() {
        let cells = draw(Scene::Horizon, 240, 520);
        let solid: Vec<usize> = cells.chunks(240).map(|row| row.iter().filter(|cell| **cell == 255).count()).collect();
        let most = solid.iter().copied().max().unwrap_or_default();
        assert!(most > 5 && most < 80, "{most}");
        assert!(solid.iter().position(|count| *count > 0).unwrap() as f64 > 520. - 240. / 1.3);
    }

    #[test]
    fn no_star_shines_through_the_eclipse_and_a_pane_without_a_size_is_empty() {
        let cells = draw(Scene::Eclipse, 560, 340);
        let (middle, reach) = ((280. + 0.62 * 280.) as usize, 40);
        for y in 170 - reach..170 + reach {
            assert!(cells[y * 560 + middle - reach..y * 560 + middle + reach].iter().all(|cell| *cell == 0));
        }
        assert!(draw(Scene::Moon, 0, 0).is_empty() && draw(Scene::Moon, 40, 0).is_empty());
    }
}
