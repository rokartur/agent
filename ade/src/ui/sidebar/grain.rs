//! The grain on the sidebar's surface: the noise the web draws with an SVG filter (`feTurbulence` of the kind
//! `fractalNoise`, frequency 0.9, four octaves, stitched at 256 px) at 3.5 %. It is made once, away from the window.

use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Div, Global, RenderImage, Task, Window, canvas, div, point, px, size};
use image::{Frame, ImageBuffer, Rgba};

use super::Sidebar;

/// The side of the tile, in px.
const TILE: usize = 256;
const OCTAVES: usize = 4;
const FREQUENCY: f32 = 0.9;
/// The cells of the lattice before it repeats.
const LATTICE: usize = 256;
const OPACITY: f32 = 0.035;

/// The tile of each density of the screen that has shown it, None while it is made.
#[derive(Default)]
struct Tiles([Option<Arc<RenderImage>>; 2], [Option<Task<()>>; 2]);

impl Global for Tiles {}

/// The generator of the SVG specification: minimal standard, by Park and Miller.
struct Random(i64);

impl Random {
    fn next(&mut self) -> i64 {
        const MOST: i64 = 2_147_483_647;
        let next = 16807 * (self.0 % 127_773) - 2836 * (self.0 / 127_773);
        self.0 = if next <= 0 { next + MOST } else { next };
        self.0
    }
}

struct Noise {
    lattice: Vec<usize>,
    /// A direction for each cell, for each of red, green, blue and alpha.
    gradients: [Vec<[f32; 2]>; 4],
}

impl Noise {
    fn new() -> Noise {
        let mut random = Random(1);
        let gradients = [(); 4].map(|()| {
            let mut gradient = || {
                let mut along = || (random.next() % (2 * LATTICE as i64) - LATTICE as i64) as f32 / LATTICE as f32;
                let (x, y) = (along(), along());
                let long = x.hypot(y).max(f32::MIN_POSITIVE);
                [x / long, y / long]
            };
            (0..LATTICE).map(|_| gradient()).collect::<Vec<_>>()
        });
        let mut lattice: Vec<usize> = (0..LATTICE).collect();
        for at in (1..LATTICE).rev() {
            lattice.swap(at, random.next() as usize % LATTICE);
        }
        Noise { lattice, gradients }
    }

    /// One octave at a point of the lattice, which repeats every `wrap` cells.
    fn at(&self, channel: usize, x: f32, y: f32, wrap: usize) -> f32 {
        let cell = |at: f32| (at.floor() as usize % wrap, (at.floor() as usize + 1) % wrap, at.fract());
        let ((left, right, dx), (top, bottom, dy)) = (cell(x), cell(y));
        let ease = |t: f32| t * t * (3. - 2. * t);
        let mix = |a: f32, b: f32, t: f32| a + t * (b - a);
        let toward = |column: usize, row: usize, dx: f32, dy: f32| {
            let cell = self.lattice[(self.lattice[column % LATTICE] + row) % LATTICE];
            let [x, y] = self.gradients[channel][cell];
            x * dx + y * dy
        };
        let upper = mix(toward(left, top, dx, dy), toward(right, top, dx - 1., dy), ease(dx));
        let lower = mix(toward(left, bottom, dx, dy - 1.), toward(right, bottom, dx - 1., dy - 1.), ease(dx));
        mix(upper, lower, ease(dy))
    }

    fn sum(&self, channel: usize, x: f32, y: f32, wrap: usize) -> f32 {
        let octave = |octave: usize| {
            let by = 1 << octave;
            self.at(channel, x * by as f32, y * by as f32, wrap * by) / by as f32
        };
        ((0..OCTAVES).map(octave).sum::<f32>() + 1.) / 2.
    }
}

/// The filter works on linear light, the screen does not.
fn encoded(linear: f32) -> f32 {
    if linear <= 0.003_130_8 { linear * 12.92 } else { 1.055 * linear.powf(1. / 2.4) - 0.055 }
}

/// The tile for a screen of `density` pixels a px, in the engine's order: blue, green, red, alpha.
fn tile(density: usize) -> RenderImage {
    let noise = Noise::new();
    let side = TILE * density;
    // The nearest frequency at which the tile's edges meet.
    let cells = ((FREQUENCY * TILE as f32).round()) as usize;
    // Chromium's noise is a trace denser than that; measured in its picture, where it adds up to a third of a pixel.
    let step = cells as f32 * 1.000_65 / side as f32;
    let picture = ImageBuffer::from_fn(side as u32, side as u32, |x, y| {
        // The browser takes the middle of a pixel, and counts them from one.
        let (x, y) = ((x as f32 + 1.5) * step, (y as f32 + 1.5) * step);
        let value = |channel: usize| noise.sum(channel, x, y, cells).clamp(0., 1.);
        let [red, green, blue] = [0, 1, 2].map(|channel| (encoded(value(channel)) * 255.).round() as u8);
        Rgba([blue, green, red, (value(3) * 255.).round() as u8])
    });
    RenderImage::new(vec![Frame::new(picture)])
}

fn picture(density: usize, cx: &mut App) -> Option<Arc<RenderImage>> {
    let tiles = cx.default_global::<Tiles>();
    if let Some(tile) = &tiles.0[density - 1] {
        return Some(tile.clone());
    }
    if tiles.1[density - 1].is_none() {
        let made = cx.background_spawn(async move { Arc::new(tile(density)) });
        let made = cx.spawn(async move |cx| {
            let made = made.await;
            cx.update(|cx| {
                cx.global_mut::<Tiles>().0[density - 1] = Some(made);
                cx.refresh_windows();
            });
        });
        cx.global_mut::<Tiles>().1[density - 1] = Some(made);
    }
    None
}

/// Covers the sidebar, under everything in it.
pub fn grain(window: &Window, cx: &mut Context<Sidebar>) -> Option<Div> {
    let tile = picture(if window.scale_factor() > 1. { 2 } else { 1 }, cx)?;
    let paint = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let side = px(TILE as f32);
            let across = (bounds.size.width / side).ceil() as usize;
            let down = (bounds.size.height / side).ceil() as usize;
            for (column, row) in (0..down).flat_map(|row| (0..across).map(move |column| (column, row))) {
                let at = Bounds::new(bounds.origin + point(side * column as f32, side * row as f32), size(side, side));
                // A tile that cannot be drawn leaves the plain surface.
                let _ = window.paint_image(bounds.intersect(&at), at, Default::default(), tile.clone(), 0, false);
            }
        },
    );
    Some(div().absolute().inset_0().opacity(OPACITY).child(paint.size_full()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_are_those_of_the_specification() {
        // The specification's own check of its generator.
        let mut random = Random(1);
        assert_eq!((0..10_000).map(|_| random.next()).last(), Some(1_043_618_065));
    }

    #[test]
    fn the_edges_of_a_tile_meet() {
        let noise = Noise::new();
        let cells = 230;
        for channel in 0..4 {
            for at in [0.25, 17.5, 200.75] {
                let (first, over) = (noise.sum(channel, 0.3, at, cells), noise.sum(channel, 0.3 + cells as f32, at, cells));
                assert!((first - over).abs() < 1e-3, "{first} {over}");
            }
        }
    }
}
