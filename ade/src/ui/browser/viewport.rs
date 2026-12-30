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
    pub size: Extent,
}

const fn screen(id: &'static str, label: &'static str, width: f64, height: f64) -> Preset {
    Preset { id, label, size: extent(width, height) }
}

pub const PRESETS: [Preset; 17] = [
    screen("iphone-se", "iPhone SE", 375., 667.),
    screen("iphone-xr", "iPhone XR", 414., 896.),
    screen("iphone-12-pro", "iPhone 12 Pro", 390., 844.),
    screen("iphone-14-pro-max", "iPhone 14 Pro Max", 430., 932.),
    screen("pixel-7", "Pixel 7", 412., 915.),
    screen("samsung-galaxy-s8-plus", "Samsung Galaxy S8+", 360., 740.),
    screen("samsung-galaxy-s20-ultra", "Samsung Galaxy S20 Ultra", 412., 915.),
    screen("ipad-mini", "iPad Mini", 768., 1024.),
    screen("ipad-air", "iPad Air", 820., 1180.),
    screen("ipad-pro", "iPad Pro", 1024., 1366.),
    screen("surface-pro-7", "Surface Pro 7", 912., 1368.),
    screen("surface-duo", "Surface Duo", 540., 720.),
    screen("galaxy-z-fold-5", "Galaxy Z Fold 5", 344., 882.),
    screen("asus-zenbook-fold", "Asus Zenbook Fold", 853., 1280.),
    screen("samsung-galaxy-a51-71", "Samsung Galaxy A51/71", 412., 914.),
    screen("nest-hub", "Nest Hub", 1024., 600.),
    screen("nest-hub-max", "Nest Hub Max", 1280., 800.),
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
