//! Agent's addition: the pixels of a picture in sRGB, the colors a window is drawn in. A picture says in an ICC profile what
//! its numbers mean, as a Mac's screenshots and an iPhone's photos do; a browser goes by it.

use image::{DynamicImage, ImageDecoder, ImageReader, ImageResult, RgbaImage};
use moxcms::{
    ColorProfile, DataColorSpace, Layout, RenderingIntent, TransformOptions,
};
use std::io::Cursor;

/// Takes `picture` from the colors of its ICC `profile` to sRGB. One without a profile is in sRGB; one whose profile cannot
/// be read, or is of other than red, green and blue or gray, stays as it is.
pub fn to_srgb(picture: &mut RgbaImage, profile: Option<&[u8]>) {
    let Some(profile) = profile.and_then(|profile| ColorProfile::new_from_slice(profile).ok()) else {
        return;
    };
    let options = TransformOptions {
        rendering_intent: RenderingIntent::RelativeColorimetric,
        ..Default::default()
    };
    let srgb = ColorProfile::new_srgb();
    match profile.color_space {
        DataColorSpace::Rgb => {
            let Ok(transform) =
                profile.create_transform_8bit(Layout::Rgba, &srgb, Layout::Rgba, options)
            else {
                return;
            };
            // Most profiles are sRGB's own, which would only cost time and a rounding.
            let probe: Vec<u8> = (0..=255u8)
                .step_by(51)
                .flat_map(|red| (0..=255u8).step_by(51).map(move |green| (red, green)))
                .flat_map(|(red, green)| (0..=255u8).step_by(51).map(move |blue| [red, green, blue, 255]))
                .flatten()
                .collect();
            let mut probed = vec![0; probe.len()];
            if transform.transform(&probe, &mut probed).is_err()
                || probe.iter().zip(&probed).all(|(from, to)| from.abs_diff(*to) <= 1)
            {
                return;
            }
            let row = picture.width() as usize * 4;
            let mut from = vec![0; row];
            for line in picture.chunks_exact_mut(row.max(1)) {
                from.copy_from_slice(line);
                if transform.transform(&from, line).is_err() {
                    line.copy_from_slice(&from);
                }
            }
        }
        DataColorSpace::Gray => {
            let Ok(transform) =
                profile.create_transform_8bit(Layout::Gray, &srgb, Layout::Rgb, options)
            else {
                return;
            };
            let grays: Vec<u8> = (0..=255).collect();
            let mut table = vec![0; 256 * 3];
            if transform.transform(&grays, &mut table).is_err() {
                return;
            }
            for pixel in picture.chunks_exact_mut(4) {
                let at = usize::from(pixel[0]) * 3;
                pixel[..3].copy_from_slice(&table[at..at + 3]);
            }
        }
        _ => {}
    }
}

/// As [`to_srgb`], for a picture of any kind of pixels, which only one with a profile has to give up.
pub fn in_srgb(picture: DynamicImage, profile: Option<&[u8]>) -> DynamicImage {
    if profile.is_none() {
        return picture;
    }
    let mut pixels = picture.into_rgba8();
    to_srgb(&mut pixels, profile);
    pixels.into()
}

/// Reads a picture's bytes, in sRGB.
pub fn load_in_srgb(bytes: &[u8]) -> ImageResult<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()?;
    let profile = decoder.icc_profile().ok().flatten();
    Ok(in_srgb(DynamicImage::from_decoder(decoder)?, profile.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(pixel: [u8; 4], profile: &ColorProfile) -> [u8; 4] {
        let mut picture = RgbaImage::from_pixel(3, 2, image::Rgba(pixel));
        to_srgb(&mut picture, Some(&profile.encode().unwrap()));
        assert_eq!(picture.get_pixel(0, 0), picture.get_pixel(2, 1));
        picture.get_pixel(0, 0).0
    }

    #[test]
    fn a_picture_with_a_profile_is_shown_in_srgb() {
        // `#cf222e`, as Chromium writes it for a Display P3 screen.
        let red = one([190, 53, 54, 128], &ColorProfile::new_display_p3());
        for (is, should) in red.into_iter().zip([207, 34, 46, 128]) {
            assert!(is.abs_diff(should) <= 2, "{red:?}");
        }
        assert_eq!(one([12, 200, 77, 255], &ColorProfile::new_srgb()), [12, 200, 77, 255]);
    }

    #[test]
    fn a_picture_with_no_profile_or_a_broken_one_stays() {
        let mut picture = RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 4]));
        to_srgb(&mut picture, None);
        to_srgb(&mut picture, Some(b"no profile"));
        assert_eq!(picture.get_pixel(0, 0).0, [1, 2, 3, 4]);
    }
}
