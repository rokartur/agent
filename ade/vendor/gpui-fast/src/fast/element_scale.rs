//! Agent's addition: CSS `scale` of a subtree. Every primitive it paints is scaled as it enters the scene, so no
//! renderer knows of it; letters and icons are drawn from the size they have at rest, as Chromium draws a layer it
//! animates. Where the pointer meets the subtree does not change.

use crate::{Bounds, ContentMask, Pixels, Point, ScaledPixels, TransformationMatrix, Window, point, px, scene::Primitive, size};

#[derive(Clone, Copy, Debug)]
pub(crate) struct ElementScale {
    scale: f32,
    /// What keeps the point in place that all is scaled about, in device pixels.
    shift: Point<f32>,
    /// The mask around the subtree, which is not a part of it and stays.
    around: Bounds<ScaledPixels>,
}

impl ElementScale {
    fn point(&self, at: Point<ScaledPixels>) -> Point<ScaledPixels> {
        point(ScaledPixels(at.x.0 * self.scale + self.shift.x), ScaledPixels(at.y.0 * self.scale + self.shift.y))
    }

    fn length(&self, length: ScaledPixels) -> ScaledPixels {
        ScaledPixels(length.0 * self.scale)
    }

    pub(crate) fn bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        Bounds {
            origin: self.point(bounds.origin),
            size: bounds.size.map(|side| self.length(side)),
        }
    }

    /// A mask of the subtree, whose stack [`Window::with_element_pose`] has turned into the subtree's own measure.
    fn mask(&self, mask: ContentMask<ScaledPixels>) -> ContentMask<ScaledPixels> {
        ContentMask { bounds: self.bounds(mask.bounds).intersect(&self.around) }
    }

    fn matrix(&self) -> TransformationMatrix {
        TransformationMatrix {
            rotation_scale: [[self.scale, 0.], [0., self.scale]],
            translation: [self.shift.x, self.shift.y],
        }
    }

    pub(crate) fn apply(&self, primitive: &mut Primitive) {
        match primitive {
            Primitive::Shadow(shadow) => {
                shadow.bounds = self.bounds(shadow.bounds);
                shadow.shape_bounds = self.bounds(shadow.shape_bounds);
                shadow.blur_radius = self.length(shadow.blur_radius);
                shadow.corner_radii = shadow.corner_radii.map(|radius| self.length(*radius));
                shadow.shape_corner_radii = shadow.shape_corner_radii.map(|radius| self.length(*radius));
                shadow.content_mask = self.mask(shadow.content_mask);
            }
            Primitive::Quad(quad) => {
                quad.bounds = self.bounds(quad.bounds);
                quad.corner_radii = quad.corner_radii.map(|radius| self.length(*radius));
                quad.border_widths = quad.border_widths.map(|width| self.length(*width));
                quad.content_mask = self.mask(quad.content_mask);
            }
            Primitive::Path(path) => path.scale(self.scale, self.shift, self.mask(*path.content_mask())),
            Primitive::Underline(line) => {
                line.bounds = self.bounds(line.bounds);
                line.thickness = self.length(line.thickness);
                line.wave_thickness = self.length(line.wave_thickness);
                line.content_mask = self.mask(line.content_mask);
            }
            Primitive::MonochromeSprite(sprite) => {
                sprite.transformation = self.matrix().compose(sprite.transformation);
                sprite.content_mask = self.mask(sprite.content_mask);
            }
            Primitive::SubpixelSprite(sprite) => {
                sprite.transformation = self.matrix().compose(sprite.transformation);
                sprite.content_mask = self.mask(sprite.content_mask);
            }
            Primitive::PolychromeSprite(sprite) => {
                sprite.bounds = self.bounds(sprite.bounds);
                sprite.corner_radii = sprite.corner_radii.map(|radius| self.length(*radius));
                sprite.content_mask = self.mask(sprite.content_mask);
            }
            // The system draws these, where they are laid out.
            Primitive::Surface(_) | Primitive::NativeView(_) => {}
        }
    }
}

/// Whether what is drawn now is scaled: nothing of it is then kept for the next frame, which may scale it otherwise.
#[inline]
pub(crate) fn active(window: &Window) -> bool {
    window.next_frame.scene.fast_element_scale.is_some()
}

impl Window {
    /// Draws what `f` draws at `scale`, around the point `about`. An element calls it in each of its phases, for its
    /// layout without a point.
    pub fn with_element_scale<R>(&mut self, scale: f32, about: Option<Point<Pixels>>, f: impl FnOnce(&mut Self) -> R) -> R {
        self.with_element_pose(scale, Point::default(), about, f)
    }

    /// [`Window::with_element_scale`], and `by` that much beside its place.
    pub fn with_element_pose<R>(&mut self, scale: f32, by: Point<Pixels>, about: Option<Point<Pixels>>, f: impl FnOnce(&mut Self) -> R) -> R {
        if scale == 1. && by == Point::default() {
            return f(self);
        }
        let outer = self.next_frame.scene.fast_element_scale;
        let own = match about {
            Some(about) => {
                let (about, by) = (about.scale(self.scale_factor()), by.scale(self.scale_factor()));
                let shift = point(about.x.0 * (1. - scale) + by.x.0, about.y.0 * (1. - scale) + by.y.0);
                match outer {
                    Some(outer) => ElementScale {
                        scale: outer.scale * scale,
                        shift: point(shift.x * outer.scale + outer.shift.x, shift.y * outer.scale + outer.shift.y),
                        around: outer.around,
                    },
                    None => ElementScale { scale, shift, around: self.snapped_content_mask().bounds },
                }
            }
            None => ElementScale { scale, shift: point(0., 0.), around: Bounds { origin: point(ScaledPixels(0.), ScaledPixels(0.)), size: size(ScaledPixels(0.), ScaledPixels(0.)) } },
        };
        // What the mask around shows of the subtree, where the subtree is laid out: a part that only comes into sight by
        // the move is not cut away before it. A device pixel more, for what is rounded; `around` cuts at the very edge.
        let within = about.filter(|_| scale > 0.001 && self.invalidator.is_painting()).map(|about| {
            let mask = self.content_mask().bounds;
            let back = |at: Point<Pixels>| point(about.x + (at.x - by.x - about.x) / scale, about.y + (at.y - by.y - about.y) / scale);
            let more = px(1. / (self.scale_factor() * scale));
            ContentMask { bounds: Bounds::from_corners(back(mask.origin), back(mask.bottom_right())).dilate(more) }
        });
        let masked = within.is_some();
        self.content_mask_stack.extend(within);
        self.next_frame.scene.fast_element_scale = Some(own);
        let result = f(self);
        self.next_frame.scene.fast_element_scale = outer;
        if masked {
            self.content_mask_stack.pop();
        }
        result
    }

    /// [`Window::with_element_pose`] for the `scale` and `translate` of a style, with the element's bounds once it has
    /// them.
    pub(crate) fn with_style_scale<R>(&mut self, style: &crate::Style, bounds: Option<Bounds<Pixels>>, f: impl FnOnce(&mut Self) -> R) -> R {
        if style.scale.is_none() && style.translate.is_none() {
            return f(self);
        }
        let (scale, origin) = style.scale.unwrap_or((1., point(0.5, 0.5)));
        let about = bounds.map(|bounds| point(bounds.left() + bounds.size.width * origin.x, bounds.top() + bounds.size.height * origin.y));
        self.with_element_pose(scale, style.translate.unwrap_or_default(), about, f)
    }
}
