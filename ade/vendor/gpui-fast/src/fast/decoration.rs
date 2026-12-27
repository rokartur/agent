//! Agent's addition: what a theme's CSS may give an element and GPUI had no style for: an `outline` around it, and a
//! picture on its background. A style is data that can be written down, so it names a picture by a number.

use crate::{
    App, BorderStyle, Bounds, Corners, Edges, Hsla, Pixels, RenderImage, Style, Window, point, px, quad, size,
};
use gpui_util::collections::FxHashMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, sync::Arc};

/// A line around an element that takes no room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ElementOutline {
    /// How wide the line is.
    pub width: Pixels,
    /// How far it stands from the element's edge.
    pub offset: Pixels,
    /// Its color.
    pub color: Hsla,
    /// Whether it is dashed.
    pub dashed: bool,
}

/// How big a background picture is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum PictureSize {
    /// A pixel of it is a pixel of the window.
    #[default]
    Natural,
    /// As small as fills the element.
    Cover,
    /// As big as fits in the element.
    Contain,
    /// Wide and high as shares of the element.
    Shares(f32, f32),
}

/// A picture between an element's background color and what is in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BackgroundPicture {
    /// What [`show_picture`] knows it by. One it does not know is not drawn.
    pub id: u64,
    /// How big it is.
    pub size: PictureSize,
    /// Which share of the free room is before it, from the left and from the top.
    pub position: (f32, f32),
    /// Whether it is drawn again beside itself and under itself.
    pub repeat: (bool, bool),
}

thread_local! {
    static PICTURES: RefCell<FxHashMap<u64, Arc<RenderImage>>> = RefCell::default();
}

/// Makes `image` the picture of that number, or no picture, and drops the one it was from every window.
pub fn show_picture(id: u64, image: Option<Arc<RenderImage>>, cx: &mut App) {
    let before = PICTURES.with_borrow_mut(|pictures| match image {
        Some(image) => pictures.insert(id, image),
        None => pictures.remove(&id),
    });
    if let Some(before) = before {
        cx.drop_image(before, None);
    }
}

/// The most copies of a repeated picture: a tiny one in a big window is not worth a million.
const COPIES: f32 = 4096.;

impl BackgroundPicture {
    /// Where the copies stand in `element`, for a picture of `natural` size.
    fn places(&self, element: Bounds<Pixels>, natural: crate::Size<Pixels>) -> Vec<Bounds<Pixels>> {
        let (wide, tall) = (f32::from(element.size.width), f32::from(element.size.height));
        let (own_wide, own_tall) = (f32::from(natural.width).max(1.), f32::from(natural.height).max(1.));
        let scaled = |by: f32| (own_wide * by, own_tall * by);
        let (width, height) = match self.size {
            PictureSize::Natural => (own_wide, own_tall),
            PictureSize::Cover => scaled((wide / own_wide).max(tall / own_tall)),
            PictureSize::Contain => scaled((wide / own_wide).min(tall / own_tall)),
            PictureSize::Shares(across, down) => (wide * across, tall * down),
        };
        if width <= 0. || height <= 0. {
            return Vec::new();
        }
        // The copies of one direction: the first at or before the element's edge, then up to its other edge.
        let line = |room: f32, own: f32, share: f32, repeat: bool| {
            let at = (room - own) * share;
            if !repeat {
                return (at, 1.);
            }
            let first = at - (at / own).ceil() * own;
            (first, ((room - first) / own).ceil().max(1.))
        };
        let (left, across) = line(wide, width, self.position.0, self.repeat.0);
        let (top, down) = line(tall, height, self.position.1, self.repeat.1);
        if across * down > COPIES {
            return Vec::new();
        }
        let mut places = Vec::new();
        for row in 0..down as usize {
            for column in 0..across as usize {
                let corner = point(px(left + column as f32 * width), px(top + row as f32 * height));
                places.push(Bounds::new(element.origin + corner, size(px(width), px(height))));
            }
        }
        places
    }
}

/// Paints the picture of `style`, over the background color of the element.
pub(crate) fn paint_picture(style: &Style, bounds: Bounds<Pixels>, radii: Corners<Pixels>, window: &mut Window) {
    let Some(picture) = style.picture else { return };
    let Some(image) = PICTURES.with_borrow(|pictures| pictures.get(&picture.id).cloned()) else { return };
    let natural = image.render_size(0);
    for place in picture.places(bounds, natural) {
        if let Err(error) = window.paint_image(bounds, place, radii, image.clone(), 0, false) {
            log::error!("a background picture was not painted: {error:#}");
            return;
        }
    }
}

/// Paints the outline of `style`, over the element and what is in it.
pub(crate) fn paint_outline(style: &Style, bounds: Bounds<Pixels>, radii: Corners<Pixels>, window: &mut Window) {
    let Some(outline) = style.outline.filter(|outline| outline.width > Pixels::ZERO && !outline.color.is_transparent())
    else {
        return;
    };
    let out = outline.width + outline.offset;
    let radii = radii.map(|radius| if *radius > Pixels::ZERO { (*radius + out).max(Pixels::ZERO) } else { Pixels::ZERO });
    let style = if outline.dashed { BorderStyle::Dashed } else { BorderStyle::Solid };
    let mut clear = outline.color;
    clear.a = 0.;
    window.paint_quad(quad(bounds.dilate(out), radii, clear, Edges::all(outline.width), outline.color, style));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(picture: BackgroundPicture, wide: f32, tall: f32) -> Vec<[f32; 4]> {
        let element = Bounds::new(point(px(10.), px(20.)), size(px(200.), px(100.)));
        let rect = |place: Bounds<Pixels>| [place.origin.x, place.origin.y, place.size.width, place.size.height].map(f32::from);
        picture.places(element, size(px(wide), px(tall))).into_iter().map(rect).collect()
    }

    #[test]
    fn a_picture_covers_fits_and_repeats_as_css_says() {
        let middle = BackgroundPicture { position: (0.5, 0.5), ..BackgroundPicture::default() };
        assert_eq!(places(BackgroundPicture { size: PictureSize::Cover, ..middle }, 50., 50.), [[10., -30., 200., 200.]]);
        assert_eq!(places(BackgroundPicture { size: PictureSize::Contain, ..middle }, 50., 50.), [[60., 20., 100., 100.]]);
        assert_eq!(places(BackgroundPicture { size: PictureSize::Shares(1., 0.5), ..middle }, 50., 50.), [[10., 45., 200., 50.]]);
        assert_eq!(places(middle, 50., 50.), [[85., 45., 50., 50.]]);
        let row = places(BackgroundPicture { repeat: (true, false), ..middle }, 80., 50.);
        assert_eq!(row, [[-10., 45., 80., 50.], [70., 45., 80., 50.], [150., 45., 80., 50.]]);
        // One pixel over and over is a color, not a picture.
        assert!(places(BackgroundPicture { repeat: (true, true), ..middle }, 1., 1.).is_empty());
    }
}
