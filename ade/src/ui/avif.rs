//! AVIF, which Chromium drew and the engine does not read: the system turns it into a PNG, of an animation the first
//! picture.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, Asset, Image, ImageCacheError, ImageFormat, ImageSource, RenderImage};

pub const MIME: &str = "image/avif";

/// The picture in `bytes`. It takes as long as decoding does, so it runs off the main thread.
pub fn image(bytes: &[u8]) -> Option<Image> {
    Some(Image::from_bytes(ImageFormat::Png, super::files::image::through_the_system(bytes)?))
}

/// An AVIF that is read once a frame draws it, and kept as every other picture is.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Avif {
    File(PathBuf),
    Bytes(Arc<[u8]>),
}

impl Asset for Avif {
    type Source = Avif;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(source: Avif, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let svg = cx.svg_renderer();
        async move {
            let read = match source {
                Avif::File(path) => std::fs::read(path).ok().and_then(|bytes| image(&bytes)),
                Avif::Bytes(bytes) => image(&bytes),
            };
            read.ok_or_else(|| ImageCacheError::Asset("the system cannot read this AVIF".into()))?.to_image_data(svg).map_err(Into::into)
        }
    }
}

impl From<Avif> for ImageSource {
    fn from(avif: Avif) -> ImageSource {
        ImageSource::Custom(Arc::new(move |window, cx| window.use_asset::<Avif>(&avif, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELDS: &[u8] = include_bytes!("../../tests/fixtures/fields.avif");

    #[test]
    fn an_avif_becomes_a_picture_the_engine_reads() {
        let picture = image(FIELDS).unwrap();
        assert_eq!(picture.format(), ImageFormat::Png);
        assert!(picture.bytes().starts_with(b"\x89PNG"));
        assert!(image(b"no picture").is_none());
    }

    #[gpui_kit::test]
    async fn an_avif_is_read_from_its_file_or_its_bytes(cx: &mut gpui_kit::TestAppContext) {
        let load = |source, cx: &mut gpui_kit::TestAppContext| {
            cx.update(|cx| {
                let read = Avif::load(source, cx);
                cx.background_executor().spawn(read)
            })
        };
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fields.avif");
        for source in [Avif::File(file.into()), Avif::Bytes(FIELDS.into())] {
            let read = load(source, cx).await.unwrap();
            assert_eq!((read.size(0).width.0, read.size(0).height.0), (64, 64));
        }
        assert!(load(Avif::File("/no/such.avif".into()), cx).await.is_err());
    }
}
