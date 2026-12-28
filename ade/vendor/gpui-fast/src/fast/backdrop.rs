//! Agent's addition: CSS `backdrop-filter: blur() saturate()`. What lies under an element is blurred in the element's
//! own shape before its background is painted, so a background with some alpha is glass.
//!
//! The scene carries it as a polychrome sprite whose texture no atlas has: its place in the drawing order says what is
//! under it. `gpui-fast-apple` draws it (`src/fast/backdrop.rs` there); where no renderer does, nothing is inserted.
//!
//! Two more such sprites make a whole of an element that fades, with everything in it, as CSS `opacity` and
//! `filter: blur()` do: the first keeps what is under the element, and the last brings some of it back over what the
//! element has painted.

use crate::{
    AtlasTextureId, AtlasTextureKind, AtlasTile, Bounds, ContentMask, Corners, DevicePixels, Pixels, PolychromeSprite,
    ScaledPixels, Shadow, TileId, Window, point, size,
};
use gpui_util::collections::FxHasher;
use std::cell::Cell;
use std::hash::{Hash as _, Hasher as _};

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

thread_local! {
    /// How many elements that fade the one that is painted now is in.
    static FADING: Cell<u32> = const { Cell::new(0) };
}

/// The last index of the range dynamic textures count up in from its other end.
const TEXTURE: AtlasTextureId = AtlasTextureId { index: 0xEFFF_FFFF, kind: AtlasTextureKind::Polychrome };
const STEPS: f32 = 1024.;

/// Which of the sprites without a texture one is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Undertone {
    /// What is under an element changes, by a blur in device pixels.
    Backdrop {
        /// The blur's standard deviation.
        blur: f32,
    },
    /// A fading element begins here.
    Keep {
        /// The same number as its end has.
        of: i32,
    },
    /// It ends here, and shows as much as the sprite's opacity says, blurred.
    Fade {
        /// The blur's standard deviation.
        blur: f32,
        /// The same number as its beginning has. Elements beside each other are not drawn one after the other.
        of: i32,
    },
}

/// What `sprite` is, when it is not a picture.
pub fn undertone_of(sprite: &PolychromeSprite) -> Option<Undertone> {
    let blur = sprite.tile.bounds.origin.x.0 as f32 / STEPS;
    (sprite.tile.texture_id == TEXTURE).then_some(match sprite.tile.tile_id.0 {
        1 => Undertone::Keep { of: sprite.tile.bounds.size.width.0 },
        2 => Undertone::Fade { blur, of: sprite.tile.bounds.size.width.0 },
        _ => Undertone::Backdrop { blur },
    })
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

/// Keeps the shadow of an element out of the element, as CSS does. `bounds` are the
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

    /// Paints what `f` paints within `bounds` as one picture with this opacity and, in it, a blur.
    pub(crate) fn with_fade<R>(&mut self, opacity: f32, blur: Pixels, bounds: Bounds<Pixels>, f: impl FnOnce(&mut Self) -> R) -> R {
        if opacity >= 1. && blur <= Pixels::ZERO {
            return f(self);
        }
        if !blurs_backdrops() || opacity <= 0. {
            return self.with_element_opacity(Some(opacity), f);
        }
        let bounds = self.cover_bounds(bounds);
        // Tells what fades at the same time apart, and is the same in the next frame, or a layer would draw its tiles anew.
        let depth = FADING.get();
        let mut name = FxHasher::default();
        (depth, [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height].map(|side| side.0.to_bits())).hash(&mut name);
        let of = DevicePixels(name.finish() as i32);
        let sprite = |kind: u32, window: &Self| {
            let mut sprite = backdrop_sprite(Backdrop { blur, saturate: 1. }, window.scale_factor(), opacity, bounds, window.snapped_content_mask(), Corners::default());
            sprite.tile.tile_id = TileId(kind);
            sprite.tile.bounds.size.width = of;
            sprite
        };
        let (keep, fade) = (sprite(1, self), sprite(2, self));
        self.next_frame.scene.insert_primitive(keep);
        FADING.set(depth + 1);
        let result = f(self);
        FADING.set(depth);
        self.next_frame.scene.insert_primitive(fade);
        result
    }
}
