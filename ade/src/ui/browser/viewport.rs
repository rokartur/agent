//! The size a page lays out at when that is not the tab's own: the presets, where the page is drawn, and how the rails
//! change it (`browser-viewport.ts`, after T3 Code; license in web/public/licenses/t3-code-MIT.txt).

use gpui_kit::{Bounds, point, px, size};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SHORTEST: f64 = 240.;
pub const LONGEST: f64 = 3840.;
const LARGEST_AREA: f64 = 3840. * 2160.;
pub const TOOLBAR_HEIGHT: f64 = 38.;
pub const RAIL: f64 = 10.;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extent {
    pub width: f64,
    pub height: f64,
}

pub const fn extent(width: f64, height: f64) -> Extent {
    Extent { width, height }
}

pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub phone: bool,
    pub size: Extent,
}

const fn phone(id: &'static str, label: &'static str, width: f64, height: f64) -> Preset {
    Preset { id, label, phone: true, size: extent(width, height) }
}

const fn tablet(id: &'static str, label: &'static str, width: f64, height: f64) -> Preset {
    Preset { id, label, phone: false, size: extent(width, height) }
}

pub const PRESETS: [Preset; 17] = [
    phone("iphone-se", "iPhone SE", 375., 667.),
    phone("iphone-xr", "iPhone XR", 414., 896.),
    phone("iphone-12-pro", "iPhone 12 Pro", 390., 844.),
    phone("iphone-14-pro-max", "iPhone 14 Pro Max", 430., 932.),
    phone("pixel-7", "Pixel 7", 412., 915.),
    phone("samsung-galaxy-s8-plus", "Samsung Galaxy S8+", 360., 740.),
    phone("samsung-galaxy-s20-ultra", "Samsung Galaxy S20 Ultra", 412., 915.),
    tablet("ipad-mini", "iPad Mini", 768., 1024.),
    tablet("ipad-air", "iPad Air", 820., 1180.),
    tablet("ipad-pro", "iPad Pro", 1024., 1366.),
    tablet("surface-pro-7", "Surface Pro 7", 912., 1368.),
    phone("surface-duo", "Surface Duo", 540., 720.),
    phone("galaxy-z-fold-5", "Galaxy Z Fold 5", 344., 882.),
    tablet("asus-zenbook-fold", "Asus Zenbook Fold", 853., 1280.),
    phone("samsung-galaxy-a51-71", "Samsung Galaxy A51/71", 412., 914.),
    tablet("nest-hub", "Nest Hub", 1024., 600.),
    tablet("nest-hub-max", "Nest Hub Max", 1280., 800.),
];

impl Preset {
    pub fn of(id: &str) -> Option<&'static Preset> {
        PRESETS.iter().find(|preset| preset.id == id)
    }

    /// The size as the list shows it beside the name.
    pub fn detail(&self) -> String {
        format!("{} × {}", self.size.width, self.size.height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Viewport {
    /// The tab's own size.
    #[default]
    Fill,
    Free(Extent),
    Preset(&'static str, Extent),
}

/// Whether a viewport may have this size: whole numbers within the limits and no more area than 4K.
pub fn is_size(size: Extent) -> bool {
    let within = |value: f64| value.fract() == 0. && (SHORTEST..=LONGEST).contains(&value);
    within(size.width) && within(size.height) && size.width * size.height <= LARGEST_AREA
}

impl Viewport {
    /// The preset, turned when one of its two ways is asked for.
    pub fn preset(preset: &'static Preset, turn: Option<Turn>) -> Viewport {
        let Extent { width, height } = preset.size;
        let upright = height >= width;
        let swap = turn == Some(Turn::Landscape) && upright || turn == Some(Turn::Portrait) && !upright;
        Viewport::Preset(preset.id, if swap { extent(height, width) } else { preset.size })
    }

    /// Its size, None for the tab's own.
    pub fn size(self) -> Option<Extent> {
        match self {
            Viewport::Fill => None,
            Viewport::Free(size) | Viewport::Preset(_, size) => Some(size),
        }
    }

    /// A stored one, None for anything that is not one: a size out of range, a preset this build does not know.
    pub fn parse(value: &Value) -> Option<Viewport> {
        let kind = value.get("kind")?.as_str()?;
        if kind == "fill" {
            return Some(Viewport::Fill);
        }
        let size = extent(value.get("width")?.as_f64()?, value.get("height")?.as_f64()?);
        match kind {
            _ if !is_size(size) => None,
            "freeform" => Some(Viewport::Free(size)),
            "preset" => Preset::of(value.get("preset")?.as_str()?).map(|preset| Viewport::Preset(preset.id, size)),
            _ => None,
        }
    }

    pub fn to_value(self) -> Value {
        // Whole numbers, as every other build writes them.
        let whole = |value: f64| Value::from(value as i64);
        match self {
            Viewport::Fill => serde_json::json!({ "kind": "fill" }),
            Viewport::Free(size) => serde_json::json!({ "kind": "freeform", "width": whole(size.width), "height": whole(size.height) }),
            Viewport::Preset(id, size) => serde_json::json!({ "kind": "preset", "preset": id, "width": whole(size.width), "height": whole(size.height) }),
        }
    }
}

fn zoom_of(zoom: f64) -> f64 {
    if zoom.is_finite() && zoom > 0. { zoom } else { 1. }
}

/// Where the page is drawn, in the tab's own pixels from its top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub x: f64,
    pub y: f64,
    pub size: Extent,
    /// How much smaller than its size the page is drawn, to fit; 1 when it fits.
    pub scale: f64,
}

impl Layout {
    pub fn bounds(&self, origin: gpui_kit::Point<gpui_kit::Pixels>) -> Bounds<gpui_kit::Pixels> {
        Bounds::new(origin + point(px(self.x as f32), px(self.y as f32)), size(px(self.size.width as f32), px(self.size.height as f32)))
    }
}

/// What the device toolbar and the rails leave of the tab for the page.
pub fn area(container: Extent) -> Extent {
    extent((container.width - RAIL * 2.).max(1.), (container.height - TOOLBAR_HEIGHT - RAIL).max(1.))
}

/// A length in whole pixels: a page counts only those, and one that lacks a part of a pixel is a pixel short.
fn whole(length: f64) -> f64 {
    (length - 1e-6).ceil()
}

/// How much smaller `drawn` is in `container`. Smaller than its size, a page has the whole pixels at which it still
/// counts exactly its own: no part of a pixel over that would be one of the page's.
fn fitting(container: Extent, drawn: Extent, zoom: f64) -> f64 {
    let most = (container.width / drawn.width).min(container.height / drawn.height);
    if most >= 1. {
        return 1.;
    }
    let widest = (drawn.width * most + 1e-6).floor();
    let exact = |width: &f64| {
        let scale = width / drawn.width;
        let height = drawn.height * scale;
        (whole(height) - height) / (scale * zoom) < 1.
    };
    (0..32).map(|less| widest - f64::from(less)).filter(|width| *width >= 1.).find(exact).unwrap_or(widest.max(1.)) / drawn.width
}

/// The page in the middle of `container` at `zoom`, smaller when it does not fit.
pub fn layout(container: Extent, viewport: Viewport, zoom: f64) -> Layout {
    let container = extent(container.width.round().max(1.), container.height.round().max(1.));
    let Some(size) = viewport.size() else { return Layout { x: 0., y: 0., size: container, scale: 1. } };
    let drawn = extent(size.width * zoom_of(zoom), size.height * zoom_of(zoom));
    let scale = fitting(container, drawn, zoom_of(zoom));
    let shown = extent(whole(drawn.width * scale), whole(drawn.height * scale));
    let middle = |room: f64, length: f64| ((room - length) / 2.).round().max(0.);
    Layout { x: middle(container.width, shown.width), y: middle(container.height, shown.height), size: shown, scale }
}

/// The page under the device toolbar and between the rails.
pub fn device_layout(container: Extent, viewport: Viewport, zoom: f64) -> Layout {
    let inside = layout(area(container), viewport, zoom);
    Layout { x: inside.x + RAIL, y: inside.y + TOOLBAR_HEIGHT, ..inside }
}

/// What the engine lays the page out at for a viewport that is not the tab's own: its size before the page's zoom, and
/// how much smaller it is drawn. None for the tab's own size.
pub fn emulation(viewport: Viewport, layout: Layout, zoom: f64) -> Option<(Extent, f64)> {
    let size = viewport.size()?;
    Some((extent((size.width * zoom_of(zoom)).round(), (size.height * zoom_of(zoom)).round()), layout.scale))
}

/// The edge or corner a rail is at: -1 for the left or top one, 1 for the right or bottom one, 0 for neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Direction {
    pub x: i8,
    pub y: i8,
}

pub const SOUTH_EAST: Direction = Direction { x: 1, y: 1 };

fn at_ratio(desired: f64, ratio: f64, wide: bool) -> Extent {
    // `ratio` is width over height; for a height that leads, its inverse.
    let lead = if wide { ratio } else { 1. / ratio };
    let least = SHORTEST.max(SHORTEST * lead).ceil();
    let most = LONGEST.min(LONGEST * lead).min((LARGEST_AREA * lead).sqrt()).floor();
    let mut first = desired.round().max(least).min(most);
    let mut second = (first / lead).round();
    while first * second > LARGEST_AREA && first > least {
        first -= 1.;
        second = (first / lead).round();
    }
    if wide { extent(first, second) } else { extent(second, first) }
}

/// `start` after its edge at `direction` moved by `delta` pixels of the screen at `zoom`, within the limits, and with
/// `ratio` (width over height) kept when there is one.
pub fn resize(start: Extent, delta: Extent, zoom: f64, direction: Direction, ratio: Option<f64>) -> Extent {
    let scale = zoom_of(zoom);
    let (across, down) = (f64::from(direction.x) * delta.width, f64::from(direction.y) * delta.height);
    let desired = extent(start.width + across / scale, start.height + down / scale);
    if let Some(ratio) = ratio.filter(|ratio| ratio.is_finite() && *ratio > 0.) {
        let by_width = across != 0. || direction.y == 0;
        let by_height = down != 0. || direction.x == 0;
        let wide = match (by_width, by_height) {
            (true, false) => true,
            (false, true) => false,
            _ => (desired.width - start.width).abs() / start.width >= (desired.height - start.height).abs() / start.height,
        };
        return at_ratio(if wide { desired.width } else { desired.height }, ratio, wide);
    }
    let mut size = extent(desired.width.round().clamp(SHORTEST, LONGEST), desired.height.round().clamp(SHORTEST, LONGEST));
    if size.width * size.height > LARGEST_AREA {
        if across.abs() >= down.abs() {
            size.width = (LARGEST_AREA / size.height).floor().max(SHORTEST);
        } else {
            size.height = (LARGEST_AREA / size.width).floor().max(SHORTEST);
        }
    }
    size
}

fn from_end(start: f64, moved: f64, room: f64) -> f64 {
    let edge = if start < room { (room + start) / 2. } else { start } + moved;
    if edge <= room { edge * 2. - room } else { edge }
}

fn from_start(start: f64, moved: f64, room: f64) -> f64 {
    if start > room {
        let fits = start - room;
        return if moved <= fits { start - moved } else { room - (moved - fits) * 2. };
    }
    let edge = (room - start) / 2. + moved;
    if edge >= 0. { room - edge * 2. } else { room - edge }
}

/// `start` after the rail at `direction` was dragged by `moved`, with `room` for the page: the page is in the middle, so
/// the rail stays under the pointer.
pub fn resize_from_rail(start: Extent, moved: Extent, room: Extent, zoom: f64, direction: Direction, ratio: Option<f64>) -> Extent {
    let scale = zoom_of(zoom);
    let side = |length: f64, direction: i8, moved: f64, room: f64| match direction {
        1 => from_end(length, moved, room),
        -1 => from_start(length, moved, room),
        _ => length,
    };
    let (width, height) = (start.width * scale, start.height * scale);
    let across = (side(width, direction.x, moved.width, room.width) - width) * f64::from(direction.x);
    let down = (side(height, direction.y, moved.height, room.height) - height) * f64::from(direction.y);
    resize(start, extent(across, down), scale, direction, ratio)
}

/// The size that fills what the device toolbar leaves of `container`, within the limits.
pub fn responsive(container: Extent, zoom: f64) -> Extent {
    let (area, scale) = (area(container), zoom_of(zoom));
    resize(extent(area.width / scale, area.height / scale), extent(0., 0.), 1., SOUTH_EAST, None)
}

/// The viewport the device toolbar starts with: the default of Settings when that is a size, else the page's size now.
pub fn for_toggle(default: Viewport, panel: Option<Extent>, zoom: f64) -> Viewport {
    if default != Viewport::Fill {
        return default;
    }
    Viewport::Free(panel.map_or(extent(1024., 768.), |panel| responsive(panel, zoom)))
}

/// The ratio that was locked, while the viewport still rounds to it, so that rounded sizes do not drift from it. One that
/// was changed some other way locks its own.
pub fn locked(ratio: Option<f64>, viewport: Viewport) -> Option<f64> {
    let (ratio, Extent { width, height }) = ratio.zip(viewport.size())?;
    let holds = (width / ratio).round() == height || (height * ratio).round() == width;
    Some(if holds { ratio } else { width / height })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn preset(id: &str) -> Viewport {
        Viewport::preset(Preset::of(id).unwrap(), None)
    }

    #[test]
    fn every_preset_is_a_size_a_viewport_may_have_and_turns() {
        assert!(PRESETS.iter().all(|preset| is_size(preset.size)));
        assert_eq!(Preset::of("iphone-12-pro").unwrap().detail(), "390 × 844");
        let turned = |id, turn| Viewport::preset(Preset::of(id).unwrap(), Some(turn)).size().unwrap();
        assert_eq!(turned("iphone-se", Turn::Landscape), extent(667., 375.));
        assert_eq!(turned("iphone-se", Turn::Portrait), extent(375., 667.));
        // The Nest Hub lies down by itself.
        assert_eq!(preset("nest-hub").size(), Some(extent(1024., 600.)));
        assert_eq!(turned("nest-hub", Turn::Portrait), extent(600., 1024.));
        assert_eq!(turned("nest-hub", Turn::Landscape), extent(1024., 600.));
    }

    #[test]
    fn a_stored_viewport_is_read_only_when_it_is_one() {
        for (width, height, good) in [(240., 240., true), (3840., 2160., true), (239., 600., false), (3841., 600., false), (3840., 2161., false), (800.5, 600., false), (f64::NAN, 600., false)] {
            assert_eq!(is_size(extent(width, height)), good, "{width}x{height}");
        }
        for stored in [json!({ "kind": "fill" }), json!({ "kind": "freeform", "width": 800, "height": 600 }), json!({ "kind": "preset", "preset": "pixel-7", "width": 915, "height": 412 })] {
            assert_eq!(Viewport::parse(&stored).unwrap().to_value(), stored);
        }
        for stored in [
            json!(null),
            json!("fill"),
            json!({}),
            json!({ "kind": "freeform", "width": 100, "height": 600 }),
            json!({ "kind": "freeform", "width": "800", "height": 600 }),
            json!({ "kind": "preset", "preset": "iphone-99", "width": 375, "height": 667 }),
            json!({ "kind": "preset", "width": 375, "height": 667 }),
            json!({ "kind": "window", "width": 800, "height": 600 }),
        ] {
            assert_eq!(Viewport::parse(&stored), None, "{stored}");
        }
        assert_ne!(preset("pixel-7"), preset("samsung-galaxy-s20-ultra"));
    }

    #[test]
    fn the_page_is_in_the_middle_and_smaller_when_it_does_not_fit() {
        let place = |x, y, width, height, scale| Layout { x, y, size: extent(width, height), scale };
        assert_eq!(layout(extent(800.4, 600.6), Viewport::Fill, 1.), place(0., 0., 800., 601., 1.));
        assert_eq!(emulation(Viewport::Fill, layout(extent(800., 600.), Viewport::Fill, 1.), 1.), None);
        let phone = preset("iphone-se");
        assert_eq!(layout(extent(1000., 900.), phone, 1.), place(313., 117., 375., 667., 1.));
        assert_eq!(layout(extent(640., 500.), Viewport::Free(extent(1280., 800.)), 1.), place(0., 50., 640., 400., 0.5));
        // The page lays out at the preset's size whatever the zoom: the engine is told the size before zoom.
        let roomy = layout(extent(1000., 1100.), phone, 1.5);
        assert_eq!((roomy.size, roomy.scale), (extent(563., 1001.), 1.));
        assert_eq!(emulation(phone, roomy, 1.5), Some((extent(563., 1001.), 1.)));
        let tight = layout(extent(1000., 667.), phone, 2.);
        assert_eq!((tight.size, tight.scale, tight.x), (extent(375., 667.), 0.5, 313.));
        assert_eq!(emulation(phone, tight, 2.), Some((extent(750., 1334.), 0.5)));
        assert_eq!(area(extent(420., 800.)), extent(400., 752.));
        // Every size a page is drawn at, its own whole pixels come out again.
        for height in 300..667 {
            let small = layout(extent(500., f64::from(height)), phone, 1.);
            assert!(small.size.height <= f64::from(height), "{height}: {small:?}");
            let counted = (small.size.width / small.scale + 1e-6, small.size.height / small.scale + 1e-6);
            assert_eq!((counted.0.floor(), counted.1.floor()), (375., 667.), "{height}: {small:?}");
        }
        assert_eq!(device_layout(extent(420., 800.), phone, 1.), place(23., 81., 375., 667., 1.));
        assert_eq!(area(extent(5., 5.)), extent(1., 1.));
    }

    const EAST: Direction = Direction { x: 1, y: 0 };
    const SOUTH: Direction = Direction { x: 0, y: 1 };
    const WEST: Direction = Direction { x: -1, y: 0 };

    #[test]
    fn a_dragged_rail_stays_under_the_pointer() {
        let room = extent(1120., 818.);
        let drag = |start, moved, room, zoom, direction| resize_from_rail(start, moved, room, zoom, direction, None);
        assert_eq!(drag(extent(1120., 818.), extent(-100., -50.), room, 1., SOUTH_EAST), extent(920., 718.));
        assert_eq!(drag(extent(800., 600.), extent(300., 0.), extent(1200., 800.), 1., EAST), extent(1300., 600.));
        assert_eq!(drag(extent(560., 409.), extent(-100., 0.), room, 2., EAST), extent(460., 409.));
        assert_eq!(drag(extent(800., 600.), extent(50., 0.), extent(1200., 800.), 1., WEST), extent(700., 600.));
        assert_eq!(drag(extent(800., 600.), extent(-50., 0.), extent(1200., 800.), 1., WEST), extent(900., 600.));
    }

    #[test]
    fn a_new_size_stays_within_the_limits_and_in_its_locked_shape() {
        assert_eq!(resize(extent(300., 300.), extent(-500., -500.), 1., SOUTH_EAST, None), extent(240., 240.));
        assert_eq!(resize(extent(3000., 2000.), extent(5000., 0.), 1., EAST, None), extent(3840., 2000.));
        assert_eq!(resize(extent(3840., 2000.), extent(0., 5000.), 1., SOUTH, None), extent(3840., 2160.));
        assert_eq!(resize(extent(800., 600.), extent(100., 50.), 2., SOUTH_EAST, None), extent(850., 625.));
        let shape = Some(4. / 3.);
        assert_eq!(resize(extent(800., 600.), extent(100., 0.), 1., EAST, shape), extent(900., 675.));
        assert_eq!(resize(extent(800., 600.), extent(0., -150.), 1., SOUTH, shape), extent(600., 450.));
        assert_eq!(resize(extent(800., 600.), extent(-5000., 0.), 1., EAST, shape), extent(320., 240.));
        let ratio = 375. / 667.;
        assert_eq!(locked(Some(ratio), preset("iphone-se")), Some(ratio));
        assert_eq!(locked(Some(ratio), Viewport::Free(extent(300., 534.))), Some(ratio));
        assert_eq!(locked(Some(ratio), Viewport::Free(extent(800., 600.))), Some(800. / 600.));
        assert_eq!((locked(None, preset("iphone-se")), locked(Some(ratio), Viewport::Fill)), (None, None));
    }

    #[test]
    fn the_device_toolbar_starts_with_the_default_or_the_size_there_is() {
        let tablet = preset("ipad-mini");
        assert_eq!(for_toggle(tablet, Some(extent(900., 700.)), 1.), tablet);
        assert_eq!(for_toggle(Viewport::Fill, Some(extent(900., 700.)), 1.), Viewport::Free(extent(880., 652.)));
        assert_eq!(responsive(extent(900., 700.), 2.), extent(440., 326.));
        assert_eq!(responsive(extent(100., 100.), 1.), extent(240., 240.));
        assert_eq!(for_toggle(Viewport::Fill, None, 1.), Viewport::Free(extent(1024., 768.)));
    }
}
