use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::files::annotate;
use crate::ui::kit::button::Button;

/// The picture of `annotate.tsx`: 200 by 120 pixels of one blue.
fn picture() -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    let blue = image::RgbaImage::from_pixel(200, 120, image::Rgba([32, 96, 160, 255]));
    blue.write_to(&mut png, image::ImageFormat::Png).expect("a picture in memory is written");
    png.into_inner()
}

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let draw = Button::new("draw").label("Draw").on_click(|_, window, cx| annotate("shot.png".into(), picture(), |_, _, _, _| {}, window, cx));
    div().p(px(24.)).flex().items_start().child(draw).into_any_element()
}
