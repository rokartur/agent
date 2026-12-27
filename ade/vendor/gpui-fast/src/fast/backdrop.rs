//! Agent's addition: CSS `backdrop-filter: blur() saturate()`. What lies under an element is blurred in the element's
//! own shape before its background is painted, so a background with some alpha is glass.
//!
//! The scene carries it as a polychrome sprite whose texture no atlas has: its place in the drawing order says what is
//! under it. `gpui-fast-apple` draws it (`src/fast/backdrop.rs` there); where no renderer does, nothing is inserted.

use crate::{
    AtlasTextureId, AtlasTextureKind, AtlasTile, Bounds, ContentMask, Corners, DevicePixels, Pixels, PolychromeSprite,
    ScaledPixels, Shadow, TileId, Window, point, size,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How what lies under an element is changed before the element is painted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Backdrop {
    /// The standard deviation of the blur, the radius CSS gives it.
    pub blur: Pixels,
    /// How strong the colors are, 1 as they were.
    pub saturate: f32,
}

/// The last index of the range dynamic textures count up in from its other end.
const TEXTURE: AtlasTextureId = AtlasTextureId { index: 0xEFFF_FFFF, kind: AtlasTextureKind::Polychrome };
const STEPS: f32 = 1024.;

/// The blur in device pixels and the saturation, when `sprite` is a backdrop.
pub fn backdrop_of(sprite: &PolychromeSprite) -> Option<(f32, f32)> {
    let kept = sprite.tile.bounds.origin;
    (sprite.tile.texture_id == TEXTURE).then(|| (kept.x.0 as f32 / STEPS, kept.y.0 as f32 / STEPS))
}

/// Whether what is under an element can be blurred here.
pub const fn blurs_backdrops() -> bool {
    cfg!(any(target_os = "macos", target_os = "ios"))
}

/// The sprite that carries `backdrop` in a scene drawn at `scale`.
pub fn backdrop_sprite(
    backdrop: Backdrop,
    scale: f32,
    opacity: f32,
    bounds: Bounds<ScaledPixels>,
    content_mask: ContentMask<ScaledPixels>,
    corner_radii: Corners<ScaledPixels>,
) -> PolychromeSprite {
    let steps = |value: f32| DevicePixels((value * STEPS).round() as i32);
    PolychromeSprite {
        order: 0,
        pad: 0,
        tile: AtlasTile {
            texture_id: TEXTURE,
            tile_id: TileId(0),
            padding: 0,
            bounds: Bounds {
                origin: point(steps(f32::from(backdrop.blur) * scale), steps(backdrop.saturate)),
                size: size(DevicePixels(0), DevicePixels(0)),
            },
        },
        grayscale: false.into(),
        opacity,
        bounds,
        content_mask,
        corner_radii,
    }
}

/// Keeps the shadow of an element with a backdrop out of the element, as CSS does with every shadow. `bounds` are the
/// element's. The free corners say how far its edges stand from the shadow's: left, top, right and bottom.
pub(crate) fn cut_out(shadow: &mut Shadow, bounds: Bounds<ScaledPixels>) {
    let shape = shadow.shape_bounds;
    shadow.pad = 1;
    shadow.corner_radii = Corners {
        top_left: bounds.left() - shape.left(),
        top_right: bounds.top() - shape.top(),
        bottom_right: shape.right() - bounds.right(),
        bottom_left: shape.bottom() - bounds.bottom(),
    };
}

impl Window {
    /// Changes what was painted so far in the shape of an element, whose background comes next.
    pub fn paint_backdrop(&mut self, bounds: Bounds<Pixels>, corner_radii: Corners<Pixels>, backdrop: Backdrop) {
        if !blurs_backdrops() {
            return;
        }
        self.invalidator.debug_assert_paint();
        let snapped = self.snap_bounds(bounds);
        let sprite = backdrop_sprite(
            backdrop,
            self.scale_factor(),
            self.element_opacity(),
            snapped,
            self.snapped_content_mask(),
            self.snap_corner_radii(corner_radii, bounds.size, snapped.size),
        );
        self.next_frame.scene.insert_primitive(sprite);
    }
}
