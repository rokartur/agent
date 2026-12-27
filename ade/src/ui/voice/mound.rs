//! The voice as a mound of characters or dots, and each word heard as dots that fly from it into place
//! (`voice-mound.tsx`). After https://x.com/linziyan0410/status/2136280056049856848.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, BoxShadow, Font, Hsla, IntoElement, Pixels, Point, SharedString, Window, canvas, fill, point, px, size};

use super::prefs::VoiceLook;

const CELL: (f32, f32) = (6., 8.);
const ROWS: f32 = 9.;
/// From the edge of the mound to its middle.
const RAMP: &[u8] = b"/|()!?1jtfrxnuvczXYUJCLQ0OZmwqpdbkhao*#%&8BWM$@";
/// Seconds a dot is in the air. A word fades in when its dots arrive.
const FLIGHT: f32 = 0.62;
/// The gaussian's deviation of the glow, `drop-shadow(0 0 4px)`, and its share of the text's color.
const GLOW: (f32, f32) = (4., 0.45);
/// A character in the glow, which blurs its shape away: a box of its size, with as much ink as the character has.
const INK: (f32, f32, f32) = (4.4, 5.6, 0.36);
const DOTS_PER_WORD: usize = 26;
const MAX_DOTS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Dot {
    from: (f32, f32),
    to: (f32, f32),
    start: f32,
}

/// A steady number from 0 to 1 for a cell at a moment, so that a redraw within the moment does not flicker.
fn noise(a: f32, b: f32, c: f32) -> f32 {
    let value = (f64::from(a) * 127.1 + f64::from(b) * 311.7 + f64::from(c) * 74.7).sin() * 43758.5453;
    (value - value.floor()) as f32
}

/// The height of the mound, 0 to 1, at `x` from its left edge (0) to its right (1). It sways, and rises with `level`.
fn height_at(x: f32, level: f32, seconds: f32) -> f32 {
    let middle = 0.5 + 0.06 * (seconds * 1.7).sin() + 0.03 * (seconds * 3.1).sin();
    let spread = (x - middle).abs() / 0.36;
    let slope = (1. - spread).max(0.).powf(1.4);
    let ripple = 1. + 0.12 * (x * 23. + seconds * 5.).sin();
    (slope * ripple * (0.3 + 0.7 * level)).min(1.)
}

/// Which character stands in a cell `depth` (0 to 1) under the surface: thin at the edge, dense inside.
fn glyph_at(depth: f32, random: f32) -> usize {
    let at = depth.clamp(0., 1.) * 0.75 + random * 0.25;
    ((at * RAMP.len() as f32) as usize).min(RAMP.len() - 1)
}

/// Where a dot is at `progress` (0 to 1) of its flight: up from the mound, then over into the word.
fn flight_at(dot: &Dot, progress: f32) -> (f32, f32) {
    let t = progress * progress * (3. - 2. * progress);
    let over = (dot.from.0 + (dot.to.0 - dot.from.0) * 0.45, dot.from.1.min(dot.to.1) - 6.);
    let along = |a: f32, b: f32, c: f32| (1. - t).powi(2) * a + 2. * t * (1. - t) * b + t * t * c;
    (along(dot.from.0, over.0, dot.to.0), along(dot.from.1, over.1, dot.to.1))
}

/// The places of the words the field shows, written as they are laid out.
pub type Places = Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>;

/// What the mound remembers between frames.
pub struct Mound {
    born: Instant,
    shown: f32,
    dots: Vec<Dot>,
    placed: Vec<SharedString>,
}

impl Mound {
    pub fn new() -> Mound {
        Mound { born: Instant::now(), shown: 0., dots: Vec::new(), placed: Vec::new() }
    }

    /// Sends dots to the words that are new.
    fn send(&mut self, words: &[SharedString], places: &[Option<Bounds<Pixels>>], bounds: Bounds<Pixels>, level: f32, now: f32) {
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        for (index, word) in words.iter().enumerate() {
            if self.placed.get(index) == Some(word) {
                continue;
            }
            let Some(target) = places.get(index).copied().flatten() else { continue };
            for dot in 0..DOTS_PER_WORD {
                let random = |salt: f32| noise(dot as f32 + salt, index as f32, now);
                let x = 0.35 + random(0.) * 0.3;
                let to = target.origin - bounds.origin;
                self.dots.push(Dot {
                    from: (x * width, height - height_at(x, level, now) * ROWS * CELL.1),
                    to: (f32::from(to.x) + random(31.) * f32::from(target.size.width), f32::from(to.y) + f32::from(target.size.height) * (0.25 + random(57.) * 0.5)),
                    start: now + random(83.) * 0.26,
                });
            }
        }
        self.placed = words.to_vec();
        let old = self.dots.len().saturating_sub(MAX_DOTS);
        self.dots.drain(..old);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&mut self, look: VoiceLook, level: f32, still: bool, bounds: Bounds<Pixels>, font: &Font, color: Hsla, window: &mut Window) {
        let now = self.born.elapsed().as_secs_f32();
        self.shown += (level - self.shown) * 0.14;
        let (level, seconds) = if still { (0.5, 0.) } else { (self.shown, now) };
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        // Each character is shaped once a frame, from the engine's cache, and painted in many cells.
        let glyphs: Vec<_> = if look == VoiceLook::Characters {
            RAMP.iter()
                .filter_map(|letter| {
                    let run = gpui_kit::TextRun { len: 1, font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
                    let line = window.text_system().shape_line(SharedString::from((*letter as char).to_string()), px(8.), &[run], None);
                    let run = line.runs.first()?;
                    Some((run.font_id, run.glyphs.first()?.id, f32::from(line.width())))
                })
                .collect()
        } else {
            Vec::new()
        };
        let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
        let faded = |alpha: f32| Hsla { a: color.a * alpha.clamp(0., 1.), ..color };
        // In one layer the shadows lie under all quads and glyphs, whatever is painted first.
        let glow = |window: &mut Window, bounds: Bounds<Pixels>, radius: f32, alpha: f32| {
            let shadow = BoxShadow { color: faded(alpha.clamp(0., 1.) * GLOW.1), offset: Point::default(), blur_radius: px(GLOW.0), spread_radius: px(0.), inset: false };
            window.paint_drop_shadows(bounds, px(radius).into(), &[shadow]);
        };
        let round = |window: &mut Window, center: Point<Pixels>, radius: f32, alpha: f32| {
            let square = Bounds::new(center - point(px(radius), px(radius)), size(px(radius * 2.), px(radius * 2.)));
            glow(window, square, radius, alpha);
            window.paint_quad(fill(square, faded(alpha)).corner_radii(px(radius)));
        };
        let moment = (seconds * 9.).floor();
        for column in 0..(width / CELL.0) as usize {
            let x = (column as f32 + 0.5) * CELL.0;
            let filled = height_at(x / width, level, seconds) * ROWS;
            for row in 0..filled.ceil() as usize {
                let y = height - (row as f32 + 0.5) * CELL.1;
                let depth = (filled - row as f32) / 3.;
                let random = noise(column as f32, row as f32, moment);
                if look == VoiceLook::Characters {
                    let alpha = (0.35 + depth * 0.65).min(1.) * (0.7 + random * 0.3);
                    if let Some((font, glyph, wide)) = glyphs.get(glyph_at(depth, random)) {
                        glow(window, Bounds::new(at(x - INK.0 / 2., y - INK.1 / 2.), size(px(INK.0), px(INK.1))), 0., alpha * INK.2);
                        // The origin of a glyph is its baseline; its middle is about 0.35 em above it.
                        let _ = window.paint_glyph(at(x - wide / 2., y + 2.8), *font, *glyph, px(8.), faded(alpha));
                    }
                    continue;
                }
                let bright = random < 0.2 + depth * 0.35;
                round(window, at(x, y), if bright { 1.9 } else { 1. }, if bright { 1. } else { 0.35 });
            }
        }
        if still {
            self.dots.clear();
        }
        self.dots.retain(|dot| now - dot.start < FLIGHT);
        for dot in &self.dots {
            let progress = (now - dot.start) / FLIGHT;
            if progress >= 0. {
                let (x, y) = flight_at(dot, progress);
                round(window, at(x, y), 1.1, (1. - progress) * 4.);
            }
        }
    }
}

/// Fills its positioned parent. `words` are the ones the parent shows, each with its place in `places`.
pub fn mound(state: &gpui_kit::Entity<Mound>, look: VoiceLook, level: f32, words: Vec<SharedString>, places: Places, window: &mut Window, cx: &App) -> impl IntoElement + use<> {
    let state = state.clone();
    let (font, color, still) = (crate::look::look(cx).mono.clone(), crate::look::look(cx).foreground, crate::look::look(cx).reduced_motion);
    if !still {
        window.request_animation_frame();
    }
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            state.update(cx, |mound, _| {
                if !still {
                    let now = mound.born.elapsed().as_secs_f32();
                    mound.send(&words, &places.borrow(), bounds, level, now);
                }
                window.paint_layer(bounds, |window| mound.paint(look, level, still, bounds, &font, color, window));
            });
        },
    )
    .absolute()
    // Over the padding of the form, to its edges.
    .inset(px(-6.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mound_stands_in_the_middle_and_rises_with_the_voice() {
        assert_eq!(height_at(0., 1., 0.), 0.);
        assert!(height_at(0.5, 1., 0.) > height_at(0.5, 0., 0.));
        assert!(height_at(0.5, 0.5, 0.) > height_at(0.3, 0.5, 0.));
        assert_eq!((RAMP[glyph_at(0., 0.)], RAMP[glyph_at(9., 1.)]), (b'/', b'@'));
    }

    #[test]
    fn a_dot_flies_from_the_mound_into_its_word() {
        let dot = Dot { from: (10., 90.), to: (100., 10.), start: 0. };
        assert_eq!((flight_at(&dot, 0.), flight_at(&dot, 1.)), (dot.from, dot.to));
        // Up first, then over.
        assert!(flight_at(&dot, 0.5).0 < 55.);
    }
}
