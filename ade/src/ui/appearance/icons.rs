//! The icons Agent can have: its own mark or a bot's figure, white on black, black on white or in a color on black, near
//! or far, and in a mood (`app-icons.ts`). `icon_drawing` knows where everything goes: `scripts/app-icons.ts` renders
//! the bodies with Apple's Icon Composer into `assets/app-icons`, and the app adds the eyes. `app_icon` gives Agent the
//! one that is chosen.

use std::fmt::{self, Display, Formatter};
use std::io::Cursor;
use std::str::FromStr;

use gpui_kit::{DevicePixels, SvgRenderer, SvgSize, size};
use image::{ImageFormat, Rgba, Rgba32FImage, RgbaImage, imageops};
use serde::{Serialize, Serializer};

use super::icon_drawing;
use crate::ui::bots::Drawing;

macro_rules! named {
    ($(#[$doc:meta])* $kind:ident { $($value:ident: $name:literal,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $kind {
            $($value,)*
        }

        impl $kind {
            pub const ALL: &[$kind] = &[$($kind::$value,)*];

            pub fn name(self) -> &'static str {
                match self {
                    $($kind::$value => $name,)*
                }
            }

            pub fn named(name: &str) -> Option<$kind> {
                Self::ALL.iter().copied().find(|value| value.name() == name)
            }
        }
    };
}

named! {
    /// The color of a figure.
    Tone {
        White: "white",
        Black: "black",
        Red: "red",
        Orange: "orange",
        Yellow: "yellow",
        Green: "green",
        Teal: "teal",
        Blue: "blue",
        Violet: "violet",
        Purple: "purple",
        Magenta: "magenta",
        Pink: "pink",
    }
}

named! {
    /// Close leans out of the corner past the tile's edges, and far stands whole in the middle.
    Distance {
        Close: "close",
        Medium: "medium",
        Far: "far",
    }
}

named! {
    /// What the eyes say.
    Mood {
        Calm: "calm",
        Happy: "happy",
        Laughing: "laughing",
        Winking: "winking",
        Loving: "loving",
        Starry: "starry",
        Surprised: "surprised",
        Bored: "bored",
        Sleepy: "sleepy",
        Sad: "sad",
        Angry: "angry",
        Dizzy: "dizzy",
    }
}

impl Tone {
    /// The top and the bottom of a figure. Livelier than the bots' own colors, which are toned down to be read at 14 px.
    pub fn colors(self) -> [&'static str; 2] {
        match self {
            Tone::White => ["#ffffff", "#e6e6eb"],
            Tone::Black => ["#3b3b42", "#000000"],
            Tone::Red => ["#ff8a80", "#ff1f35"],
            Tone::Orange => ["#ffb950", "#ff6200"],
            Tone::Yellow => ["#ffea66", "#ffb300"],
            Tone::Green => ["#8df58f", "#0fc43a"],
            Tone::Teal => ["#66f5e3", "#00b9ae"],
            Tone::Blue => ["#73c8ff", "#0a66ff"],
            Tone::Violet => ["#a98fff", "#6233ff"],
            Tone::Purple => ["#dd94ff", "#a01cff"],
            Tone::Magenta => ["#ff85f1", "#ea12c9"],
            Tone::Pink => ["#ff94c8", "#ff2484"],
        }
    }

    /// The colors an accent can have. White and black are left out: one cannot be seen on a light window, the other on
    /// a dark one.
    pub fn accents() -> &'static [Tone] {
        &Tone::ALL[2..]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// Agent's mark, with eyes.
    Agent,
    Figure(Drawing),
}

impl Shape {
    pub fn all() -> impl Iterator<Item = Shape> {
        std::iter::once(Shape::Agent).chain(Drawing::ALL.map(Shape::Figure))
    }

    pub fn name(self) -> &'static str {
        match self {
            Shape::Agent => "agent",
            Shape::Figure(drawing) => drawing.name(),
        }
    }
}

/// An icon, by the name it is stored under: `agent-white-medium-calm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Icon {
    pub shape: Shape,
    pub tone: Tone,
    pub distance: Distance,
    pub mood: Mood,
}

impl Icon {
    /// The icon Agent is built with.
    pub const OWN: Icon = Icon { shape: Shape::Agent, tone: Tone::White, distance: Distance::Medium, mood: Mood::Calm };
}

impl Display for Icon {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        write!(to, "{}-{}-{}-{}", self.shape.name(), self.tone.name(), self.distance.name(), self.mood.name())
    }
}

impl FromStr for Icon {
    type Err = ();

    fn from_str(name: &str) -> Result<Icon, ()> {
        let parts: Vec<&str> = name.split('-').collect();
        let [shape, tone, distance, mood] = parts.as_slice() else { return Err(()) };
        let shape = Shape::all().find(|known| known.name() == *shape).ok_or(())?;
        Ok(Icon { shape, tone: Tone::named(tone).ok_or(())?, distance: Distance::named(distance).ok_or(())?, mood: Mood::named(mood).ok_or(())? })
    }
}

impl Serialize for Icon {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

// ---- pictures ----

// `BODIES`: the rendered pictures without eyes, by name; build.rs lists the folder.
include!(concat!(env!("OUT_DIR"), "/app_icons.rs"));

fn body(icon: Icon) -> &'static [u8] {
    let name = format!("{}-{}-{}", icon.shape.name(), icon.tone.name(), icon.distance.name());
    BODIES.binary_search_by_key(&name.as_str(), |(known, _)| known).map(|at| BODIES[at].1).unwrap_or_default()
}

/// `from` at `side` pixels a side. Its colors are weighed by how much of them there is, so nothing of what lies beyond
/// the tile's edge comes into it.
fn resized(from: RgbaImage, side: u32) -> RgbaImage {
    if from.dimensions() == (side, side) {
        return from;
    }
    let weighed = Rgba32FImage::from_fn(from.width(), from.height(), |x, y| {
        let [r, g, b, a] = from.get_pixel(x, y).0.map(|channel| f32::from(channel) / 255.);
        Rgba([r * a, g * a, b * a, a])
    });
    let small = imageops::resize(&weighed, side, side, imageops::FilterType::Triangle);
    RgbaImage::from_fn(side, side, |x, y| {
        let [r, g, b, a] = small.get_pixel(x, y).0;
        let whole = |channel: f32| if a > 0. { (channel * 255. / a).round() as u8 } else { 0 };
        Rgba([whole(r), whole(g), whole(b), (a * 255.).round() as u8])
    })
}

/// `icon` at `side` pixels a side.
pub fn picture(icon: Icon, side: u32, svg: &SvgRenderer) -> Result<RgbaImage, String> {
    let body = image::load_from_memory_with_format(body(icon), ImageFormat::WebP).map_err(|error| error.to_string())?;
    let mut picture = resized(body.into_rgba8(), side);
    let eyes = svg.parse_svg(icon_drawing::eyes_picture(icon).as_bytes()).map_err(|error| error.to_string())?;
    let side = DevicePixels(side as i32);
    let eyes = svg.render_parsed(&eyes, SvgSize::ExactSize(size(side, side))).map_err(|error| error.to_string())?;
    // The renderer's pictures have blue first.
    for (under, eyes) in picture.pixels_mut().zip(eyes.as_bytes(0).unwrap_or_default().as_chunks::<4>().0) {
        lay(under, [eyes[2], eyes[1], eyes[0], eyes[3]]);
    }
    Ok(picture)
}

/// Puts a color over another.
fn lay(under: &mut Rgba<u8>, over: [u8; 4]) {
    let (share, below) = (f32::from(over[3]) / 255., f32::from(under.0[3]) / 255.);
    let alpha = share + below * (1. - share);
    if share == 0. {
        return;
    }
    for channel in 0..3 {
        let mixed = f32::from(over[channel]) * share + f32::from(under.0[channel]) * below * (1. - share);
        under.0[channel] = (mixed / alpha).round() as u8;
    }
    under.0[3] = (alpha * 255.).round() as u8;
}

/// `icon` as the system shows it, `side` pixels a side. The Dock shows up to 256 pixels, a window's icon 16 to 48 on
/// Windows and Linux.
pub fn icon(icon: Icon, mac: bool, svg: &SvgRenderer) -> Result<RgbaImage, String> {
    if !mac {
        return picture(icon, 64, svg);
    }
    // macOS draws a chosen icon as it is, so it brings what Apple's template has: 824 of 1024 pixels, and a shadow.
    const SIDE: u32 = 512;
    const EDGE: u32 = 50;
    let tile = picture(icon, SIDE - 2 * EDGE, svg)?;
    let (deep, down) = (SIDE as f32 / 100., SIDE as f32 / 100.);
    let solid = |x: i64, y: i64| match u32::try_from(x - i64::from(EDGE)).ok().zip(u32::try_from(y - i64::from(EDGE)).ok()) {
        Some((x, y)) if x < tile.width() && y < tile.height() => f32::from(tile.get_pixel(x, y).0[3]) / 255.,
        _ => 0.,
    };
    let reach = (deep * 3.).ceil() as i64 + down.ceil() as i64;
    let bell = |away: f32| (-away * away / (2. * deep * deep)).exp() / (deep * std::f32::consts::TAU.sqrt());
    let (across, high): (Vec<f32>, Vec<f32>) = (-reach..=reach).map(|step| (bell(step as f32), bell(step as f32 + down))).unzip();
    let side = SIDE as usize;
    let mut rows = vec![0.; side * side];
    for (at, row) in rows.iter_mut().enumerate() {
        let (x, y) = ((at % side) as i64, (at / side) as i64);
        *row = (-reach..=reach).zip(&across).map(|(step, weight)| solid(x + step, y) * weight).sum();
    }
    Ok(RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        let row = |y: i64| if (0..side as i64).contains(&y) { rows[y as usize * side + x as usize] } else { 0. };
        let shade: f32 = (-reach..=reach).zip(&high).map(|(step, weight)| row(i64::from(y) + step) * weight).sum();
        let mut pixel = Rgba([0, 0, 0, (shade * 0.3 * 255.).round() as u8]);
        if let Some(over) = x.checked_sub(EDGE).zip(y.checked_sub(EDGE)).and_then(|(x, y)| tile.get_pixel_checked(x, y)) {
            lay(&mut pixel, over.0);
        }
        pixel
    }))
}

pub fn png(picture: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut file = Cursor::new(Vec::new());
    picture.write_to(&mut file, ImageFormat::Png).map_err(|error| error.to_string())?;
    Ok(file.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_name_and_a_body() {
        for shape in Shape::all() {
            for tone in Tone::ALL.iter().copied() {
                for distance in Distance::ALL.iter().copied() {
                    let icon = Icon { shape, tone, distance, mood: Mood::Dizzy };
                    assert_eq!(icon.to_string().parse(), Ok(icon));
                    assert!(!body(icon).is_empty(), "{icon}");
                }
            }
        }
        assert_eq!(BODIES.len(), Shape::all().count() * Tone::ALL.len() * Distance::ALL.len());
        assert_eq!(Icon::OWN.to_string(), "agent-white-medium-calm");
        for bad in ["", "agent", "agent-white-medium", "agent-white-medium-calm-", "Agent-white-medium-calm", "agent-teal2-far-sad"] {
            assert_eq!(bad.parse::<Icon>(), Err(()), "{bad}");
        }
    }

    #[gpui_kit::test]
    fn a_picture_has_its_eyes_on_its_body(cx: &mut gpui_kit::TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        let figure = Icon { shape: Shape::Figure(Drawing::Gem), tone: Tone::Red, distance: Distance::Far, mood: Mood::Surprised };
        let bare = resized(image::load_from_memory(body(figure)).unwrap().into_rgba8(), 120);
        let whole = picture(figure, 120, &svg).unwrap();
        let white = |picture: &RgbaImage| picture.pixels().filter(|pixel| pixel.0 == [255; 4]).count();
        assert_eq!(white(&bare), 0);
        assert!(white(&whole) > 60);
        // The tile's corners are clear, and nothing of the eyes is in them.
        assert_eq!((whole.get_pixel(0, 0).0[3], whole.get_pixel(60, 3).0[3]), (0, 255));

        let shown = icon(figure, true, &svg).unwrap();
        assert_eq!(shown.dimensions(), (512, 512));
        let alpha = |x, y| shown.get_pixel(x, y).0[3];
        // As wide on every side, but for the shadow, which falls down.
        assert_eq!([alpha(49, 256), alpha(462, 256), alpha(256, 49)].map(|alpha| alpha < 60), [true; 3]);
        assert_eq!([alpha(52, 256), alpha(459, 256), alpha(256, 52)], [255; 3]);
        assert!(alpha(256, 466) > alpha(256, 45) && alpha(256, 466) > 30, "{} {}", alpha(256, 466), alpha(256, 45));
        assert_eq!(png(&shown).unwrap()[..4], *b"\x89PNG");
        assert_eq!(icon(figure, false, &svg).unwrap().dimensions(), (64, 64));
    }
}
