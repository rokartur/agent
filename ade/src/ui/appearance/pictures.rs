//! The pictures a theme's CSS puts behind elements (`appearance-published.ts`): the file beside a published theme,
//! `var(--theme-background-image)`, and those the CSS carries in itself. They are read off the main thread.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use ade_core::store::Store as Host;
use base64::Engine as _;
use gpui_kit::{App, AppContext as _, Global, RenderImage, SvgRenderer, show_picture};
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader, imageops::FilterType};

use super::css::elements::THEME_PICTURE;
use crate::host;
use crate::ui::files;

/// As many pixels as the web's decoder took, and how long a side is drawn at most.
const MOST_PIXELS: u64 = 64_000_000;
const LONGEST: u32 = 4096;

#[derive(Default)]
struct Pictures {
    /// The theme's picture that is shown or being read: the id of the theme and the revision of the file.
    theme: Option<(String, String)>,
    /// How wide the theme's picture is in its file, once it is read.
    width: Option<u32>,
    /// The numbers of the pictures the CSS carries.
    carried: Vec<u64>,
}

impl Global for Pictures {}

/// How wide the picture of the theme in use is, when it has one.
pub fn width(cx: &App) -> Option<u32> {
    cx.try_global::<Pictures>()?.width
}

/// Shows the picture beside the theme in use, and no other's.
pub fn of_theme(wanted: Option<(String, String)>, cx: &mut App) {
    let pictures = cx.default_global::<Pictures>();
    if pictures.theme == wanted {
        return;
    }
    pictures.theme = wanted.clone();
    let Some((id, revision)) = wanted else {
        pictures.width = None;
        show_picture(THEME_PICTURE, None, cx);
        return;
    };
    let app = host::app(cx);
    let theme = id.clone();
    let read = cx.background_spawn(async move { read(&ade_host::themes::theme_background(app.state::<Mutex<Host>>(), theme).await?) });
    cx.spawn(async move |cx| {
        let read = read.await;
        cx.update(|cx| {
            let pictures = cx.default_global::<Pictures>();
            // Another theme may be shown by now.
            if pictures.theme.as_ref() != Some(&(id.clone(), revision)) {
                return;
            }
            pictures.width = read.as_ref().ok().map(|(_, width)| *width);
            let image = read.map(|(image, _)| image).inspect_err(|error| eprintln!("ade: the background of the theme \"{id}\" is not shown: {error}"));
            show_picture(THEME_PICTURE, image.ok(), cx);
            super::refresh(cx);
        });
    })
    .detach();
}

/// Shows the pictures the CSS in use carries, by their numbers.
pub fn of_css(wanted: BTreeMap<u64, String>, cx: &mut App) {
    let before = std::mem::replace(&mut cx.default_global::<Pictures>().carried, wanted.keys().copied().collect());
    for id in before.iter().filter(|id| !wanted.contains_key(id)) {
        show_picture(*id, None, cx);
    }
    for (id, url) in wanted.into_iter().filter(|(id, _)| !before.contains(id)) {
        let svg = cx.svg_renderer();
        let read = cx.background_spawn(async move { carried(&url, svg) });
        cx.spawn(async move |cx| {
            let Some(image) = read.await else { return };
            cx.update(|cx| {
                if cx.default_global::<Pictures>().carried.contains(&id) {
                    show_picture(id, Some(image), cx);
                    cx.refresh_windows();
                }
            });
        })
        .detach();
    }
}

/// The picture in `bytes`, turned as its camera says and no larger than a window shows, and how wide it was.
fn read(bytes: &[u8]) -> Result<(Arc<RenderImage>, u32), String> {
    let error = |error: image::ImageError| error.to_string();
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|error| error.to_string())?.into_decoder().map_err(error)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return Err(format!("{width} by {height} pixels are too many"));
    }
    let turned = decoder.orientation().map_err(error)?;
    let profile = decoder.icc_profile().ok().flatten();
    let mut picture = gpui_kit::in_srgb(DynamicImage::from_decoder(decoder).map_err(error)?, profile.as_deref());
    picture.apply_orientation(turned);
    let width = picture.width();
    if width.max(picture.height()) > LONGEST {
        picture = picture.resize(LONGEST, LONGEST, FilterType::Triangle);
    }
    let mut pixels = picture.into_rgba8();
    // The renderer takes blue first.
    pixels.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    Ok((Arc::new(RenderImage::new(vec![Frame::new(pixels)])), width))
}

/// The picture of a `data:` address.
fn carried(url: &str, svg: SvgRenderer) -> Option<Arc<RenderImage>> {
    let (head, body) = url.strip_prefix("data:image/")?.split_once(',')?;
    let kind = head.split(';').next()?.to_ascii_lowercase();
    let plain = percent_encoding::percent_decode_str(body);
    let bytes = if head.to_ascii_lowercase().ends_with(";base64") {
        let text: Vec<u8> = plain.filter(|byte| !byte.is_ascii_whitespace()).collect();
        base64::engine::general_purpose::STANDARD.decode(text).ok()?
    } else {
        plain.collect()
    };
    match kind.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => read(&bytes).ok().map(|(image, _)| image),
        kind => {
            let extension = match kind {
                "svg+xml" => "svg",
                "x-icon" => "ico",
                kind => kind,
            };
            files::image::decode(&format!("picture.{extension}"), bytes, svg).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    #[test]
    fn a_picture_is_read_whatever_stands_after_it_and_made_no_larger_than_a_window() {
        let mut bytes = base64::engine::general_purpose::STANDARD.decode(PIXEL).unwrap();
        bytes.resize(1 << 20, 0);
        assert_eq!(read(&bytes).unwrap().1, 1);
        assert!(read(b"nothing").is_err());
        let mut wide = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(LONGEST * 2, 10).write_to(&mut wide, image::ImageFormat::Png).unwrap();
        let (image, width) = read(wide.get_ref()).unwrap();
        assert_eq!((image.size(0).width.0, image.size(0).height.0, width), (4096, 5, 8192));
    }

    #[gpui_kit::test]
    fn a_picture_in_the_css_is_read_from_its_address(cx: &mut gpui_kit::TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        assert!(carried(&format!("data:image/png;base64,{PIXEL}"), svg.clone()).is_some());
        assert!(carried("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/%3E", svg.clone()).is_some());
        assert!(carried("data:image/png;base64,AAAA", svg.clone()).is_none());
        assert!(carried("data:text/html,x", svg).is_none());
    }
}
