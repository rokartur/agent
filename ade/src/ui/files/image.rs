//! Pictures of files and of archive entries (`file-preview-image.tsx`).

use std::rc::Rc;
use std::sync::Arc;

use ade_host::file_preview::PreviewStat;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Hsla, Image, ImageFormat, ObjectFit, RenderImage, SvgRenderer, Task, Window, canvas, div, img, point, px, size};

use super::kind::{FULL_MAX, extension};
use super::view::{Load, Preview, Source, load};
use crate::look::look;

pub const BROKEN: &str = "This image cannot be displayed. Check the file or open it in another app.";

/// The picture in `bytes`, by its file's name; it runs off the main thread.
pub fn decode(name: &str, bytes: Vec<u8>, svg: SvgRenderer) -> Result<Arc<RenderImage>, String> {
    let format = match extension(name).as_str() {
        "png" | "apng" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::Webp,
        "bmp" => ImageFormat::Bmp,
        "ico" => ImageFormat::Ico,
        "tif" | "tiff" => ImageFormat::Tiff,
        "svg" => ImageFormat::Svg,
        // AVIF and HEIF: the system reads them.
        _ => return through_the_system(&bytes).ok_or_else(|| BROKEN.to_string()).and_then(|png| render(ImageFormat::Png, png, svg)),
    };
    render(format, bytes, svg)
}

fn render(format: ImageFormat, bytes: Vec<u8>, svg: SvgRenderer) -> Result<Arc<RenderImage>, String> {
    Image::from_bytes(format, bytes).to_image_data(svg).map_err(|_| BROKEN.to_string())
}

/// Any picture the system knows, as a PNG; the one marked primary of a HEIF with several.
#[cfg(target_os = "macos")]
pub fn through_the_system(bytes: &[u8]) -> Option<Vec<u8>> {
    use objc2::AnyThread as _;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
    use objc2_foundation::{NSData, NSDictionary};
    let image = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &NSData::with_bytes(bytes))?;
    // As many pixels as the web's decoder took.
    if image.pixelsWide() <= 0 || image.pixelsHigh() <= 0 || image.pixelsWide().saturating_mul(image.pixelsHigh()) > 64_000_000 {
        return None;
    }
    // SAFETY: the dictionary is empty, so it holds no value of a wrong type.
    unsafe { image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.map(|data| data.to_vec())
}

#[cfg(not(target_os = "macos"))]
pub fn through_the_system(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut png = std::io::Cursor::new(Vec::new());
    heif(bytes)?.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// The picture of a HEIC or an AVIF: Windows reads neither without an extension from its store, and no Linux library
/// for them is on every desktop.
#[cfg(not(target_os = "macos"))]
pub fn heif(bytes: &[u8]) -> Option<image::RgbaImage> {
    // As many pixels as the web's decoder took.
    let options = heifer::Options::new().with_max_pixels(64_000_000).with_fallback_to_coded_color(true);
    let picture = heifer::decode_srgb_rgba8(bytes, &options).ok()?;
    image::RgbaImage::from_raw(picture.width, picture.height, picture.data)
}

/// The checkerboard behind a picture, squares of 8 px.
fn board(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let square = px(8.);
            let (columns, rows) = ((bounds.size.width / square).ceil() as usize, (bounds.size.height / square).ceil() as usize);
            window.with_content_mask(Some(gpui_kit::ContentMask { bounds, ..Default::default() }), |window| {
                for row in 0..rows {
                    for column in (0..columns).filter(|column| (row + column) % 2 == 1) {
                        let corner = bounds.origin + point(square * column as f32, square * row as f32);
                        window.paint_quad(gpui_kit::fill(gpui_kit::Bounds::new(corner, size(square, square)), color));
                    }
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// A picture on the checkerboard, never larger than it is or than the view.
pub fn picture(name: &str, image: &Arc<RenderImage>, scale: f32, cx: &App) -> gpui_kit::AnyElement {
    let natural = image.size(0);
    let natural = size(px(natural.width.0 as f32 / scale), px(natural.height.0 as f32 / scale));
    div()
        .id("picture")
        .relative()
        .flex()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .p(px(8.))
        .overflow_hidden()
        .child(board(look(cx).surface_muted))
        .child(
            // The picture itself has no role: the engine gives one to a box only.
            div()
                .id("image")
                .role(gpui_kit::Role::Image)
                .aria_label(name.to_string())
                .data("natural-width", f32::from(natural.width).round())
                .w(natural.width)
                .h(natural.height)
                .max_w_full()
                .max_h_full()
                .child(img(image.clone()).size_full().object_fit(ObjectFit::Contain)),
        )
        .into_any_element()
}

/// How many pixels of a decoded picture make one of the page: a drawing is decoded finer than it is.
pub fn density(name: &str) -> f32 {
    if extension(name) == "svg" { gpui_kit::SMOOTH_SVG_SCALE_FACTOR } else { 1. }
}

pub struct ImageView {
    file: Source,
    image: Load<Arc<RenderImage>>,
    _loading: Task<()>,
}

impl ImageView {
    pub fn new(file: Source, cx: &mut Context<ImageView>) -> ImageView {
        cx.on_release(|view, cx| view.forget(cx)).detach();
        let mut view = ImageView { file, image: Load::new(cx), _loading: Task::ready(()) };
        view.start(cx);
        view
    }

    fn forget(&mut self, cx: &mut App) {
        if let Load::Ready(image) = &self.image {
            cx.drop_image(image.clone(), None);
        }
    }

    fn start(&mut self, cx: &mut Context<ImageView>) {
        let (name, svg) = (self.file.path().to_string(), cx.svg_renderer());
        let place = |view: &mut ImageView, image, cx: &mut Context<ImageView>| {
            view.forget(cx);
            view.image = image;
        };
        self._loading = load(&self.file, FULL_MAX, move |bytes| decode(&name, bytes, svg), place, cx);
    }
}

impl Preview for ImageView {
    fn reload(&mut self, stat: Rc<PreviewStat>, _: &mut Window, cx: &mut Context<ImageView>) {
        self.file.stat = stat;
        self.start(cx);
    }
}

impl Render for ImageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ImageView>) -> impl IntoElement {
        let content = match self.image.show(cx) {
            Ok(image) => picture(self.file.path(), image, density(self.file.path()), cx),
            Err(note) => note,
        };
        div().flex().flex_col().size_full().track_focus(&self.file.focus).key_context("Preview").child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot() -> Vec<u8> {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[gpui_kit::test]
    fn a_picture_reads_and_a_broken_one_says_so(cx: &mut gpui_kit::TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        let image = decode("a/dot.PNG", dot(), svg.clone()).unwrap();
        assert_eq!((image.size(0).width.0, image.size(0).height.0), (3, 2));
        assert_eq!(decode("dot.png", b"no".to_vec(), svg.clone()).err().as_deref(), Some(BROKEN));
        let drawing = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="4"><rect width="10" height="4"/></svg>"#;
        let image = decode("dot.svg", drawing.to_vec(), svg).unwrap();
        assert_eq!(image.size(0).width.0 as f32, 10. * density("dot.svg"));
    }

    /// Four fields of 32 px: red, green, blue and white, as Apple's encoder and SVT-AV1 write them.
    #[test]
    fn a_heic_and_an_avif_become_a_png() {
        for file in [&include_bytes!("../../../tests/fixtures/fields.heic")[..], include_bytes!("../../../tests/fixtures/fields.avif")] {
            let png = image::load_from_memory(&through_the_system(file).unwrap()).unwrap().to_rgb8();
            assert_eq!(png.dimensions(), (64, 64));
            for (x, y, color) in [(16, 16, [255, 0, 0]), (48, 16, [0, 255, 0]), (16, 48, [0, 0, 255]), (48, 48, [255; 3])] {
                let seen = png.get_pixel(x, y).0;
                assert!(seen.iter().zip(color).all(|(seen, color)| seen.abs_diff(color) < 24), "{x} {y}: {seen:?}");
            }
        }
        assert!(through_the_system(b"nothing").is_none());
    }
}
