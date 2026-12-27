//! A changed picture, before and after beside each other (`review-image.tsx`). Its pixels are read only while the file
//! is open, and again after each reading of the changes: Git may describe another picture with the same words.

use std::sync::Arc;

use ade_core::review::git::DiffScope;
use ade_host::review::commands::review_image;
use ade_host::shell::AppHandle;
use base64::Engine as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Image, ImageFormat, ObjectFit, Role, SharedString, div, img, px};
use serde_json::Value;

use crate::look::look;
use crate::query::{self, Held};
use crate::ui::forge::parts::xs;

/// One side: not there, not one that can be drawn, or the picture.
#[derive(Clone)]
pub enum Shown {
    Missing,
    Broken,
    /// With how wide its pixels are.
    Picture(Arc<Image>, Option<u32>),
}

pub struct Pair {
    before: Shown,
    after: Shown,
}

fn read(data: &Value) -> Shown {
    let Some(url) = data.as_str() else { return Shown::Missing };
    let read = url.strip_prefix("data:").and_then(|rest| rest.split_once(";base64,")).and_then(|(mime, data)| {
        let format = ImageFormat::from_mime_type(mime)?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
        let wide = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().ok().and_then(|reader| reader.into_dimensions().ok()).map(|(wide, _)| wide);
        Some((Image::from_bytes(format, bytes), wide))
    });
    read.map_or(Shown::Broken, |(image, wide)| Shown::Picture(Arc::new(image), wide))
}

pub fn key(session: &str) -> String {
    format!("review-image/{session}/")
}

/// The two versions of a file in the changes read as the `revision`th.
pub fn pair(session: &str, revision: usize, scope: DiffScope, checkout: Option<String>, path: &str, old: Option<String>, cx: &mut App) -> Held<Pair> {
    let (id, path) = (session.to_string(), path.to_string());
    let key = format!("{}{revision}/{path}", key(session));
    let ask = move |app: AppHandle| {
        let (id, scope, checkout, path, old) = (id.clone(), scope.clone(), checkout.clone(), path.clone(), old.clone());
        async move {
            let pair = review_image(app.state(), id, scope, checkout, path, old).await?;
            Ok(Pair { before: read(&pair["before"]), after: read(&pair["after"]) })
        }
    };
    query::query(key, ask, cx).fresh_for(query::ALWAYS, cx)
}

pub fn view(path: &str, pair: &Held<Pair>, cx: &App) -> AnyElement {
    let look = look(cx);
    if let Some(error) = pair.error(cx) {
        return xs(div()).id("status").role(Role::Status).p(px(12.)).text_color(look.text_secondary).child(error.clone()).into_any_element();
    }
    let Some(pair) = pair.data(cx) else {
        return xs(div()).id("status").role(Role::Status).p(px(12.)).child("Loading images…").into_any_element();
    };
    let secondary = look.text_secondary;
    let side = |label: &'static str, shown: &Shown| {
        let broken = || div().flex().justify_center().child("Cannot display this image").into_any_element();
        let inside = match shown {
            Shown::Missing => div().child("Not present").into_any_element(),
            Shown::Broken => broken(),
            Shown::Picture(image, wide) => {
                let wide = *wide;
                let picture = img(image.clone()).object_fit(ObjectFit::Contain).max_h(px(320.)).max_w_full().with_fallback(broken);
                div()
                    .id(label)
                    .when_some(wide, |picture, wide| picture.data("natural-width", wide))
                    .role(Role::Image)
                    .aria_label(label)
                    .flex()
                    .justify_center()
                    .max_w_full()
                    .child(picture)
                    .into_any_element()
            }
        };
        div()
            .id(SharedString::from(format!("side-{label}")))
            .role(Role::Figure)
            .flex()
            .flex_col()
            .flex_1()
            .w_0()
            .min_w_0()
            .items_center()
            .child(div().mb(px(4.)).text_color(secondary).child(label))
            .child(inside)
    };
    xs(div())
        .id("pair")
        .role(Role::Region)
        .aria_label(SharedString::from(format!("Image comparison for {path}")))
        .flex()
        .gap(px(8.))
        .p(px(8.))
        .child(side("Before", &pair.before))
        .child(side("After", &pair.after))
        .into_any_element()
}
