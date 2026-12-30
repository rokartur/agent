//! What the tab hands the chat: a screenshot, the element the user picked as a Markdown note, or a comment on a part of
//! the page (`browser-capture.ts`). They go to the session's composer as attachments the user sends, or removes.

use std::sync::Arc;

use ade_host::browser::PickedElement;

use super::api::Shot;

/// A file for the composer.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub name: String,
    pub kind: &'static str,
    pub data: Arc<[u8]>,
}

impl Attachment {
    pub fn png(name: impl Into<String>, data: Arc<[u8]>) -> Attachment {
        Attachment { name: name.into(), kind: "image/png", data }
    }

    pub fn markdown(name: impl Into<String>, text: &str) -> Attachment {
        Attachment { name: name.into(), kind: "text/markdown", data: text.as_bytes().into() }
    }
}

/// What the tab says once a screenshot of `url` is attached.
pub fn attached_shot(url: &str) -> String {
    let place = url::Url::parse(url).ok().and_then(|url| match url.scheme() {
        "file" => url.path().rsplit('/').next().map(|name| percent_encoding::percent_decode_str(name).decode_utf8_lossy().into_owned()),
        _ => url.host_str().map(|host| url.port().map_or_else(|| host.to_string(), |port| format!("{host}:{port}"))),
    });
    match place.filter(|place| !place.is_empty()) {
        Some(place) => format!("Attached a screenshot of {place} to the message."),
        None => "Attached a screenshot to the message.".into(),
    }
}

pub fn attached_element(tag: &str) -> String {
    format!("Attached <{tag}> to the message.")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The part of an image of `size` between two points of it; a drag may end outside. None for less than two pixels.
pub fn area(start: (f64, f64), end: (f64, f64), size: (u32, u32)) -> Option<Area> {
    let side = |a: f64, b: f64, most: u32| {
        let from = a.min(b).floor().max(0.);
        let to = a.max(b).ceil().min(f64::from(most));
        (to - from >= 2.).then_some((from as u32, (to - from) as u32))
    };
    let ((x, width), (y, height)) = (side(start.0, end.0, size.0)?, side(start.1, end.1, size.1)?);
    Some(Area { x, y, width, height })
}

/// An element the user picked, with its note.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub element: Box<PickedElement>,
    pub note: String,
    pub name: String,
}

/// The note of a comment on `shot`: on the element picked, or on a part of the picture.
pub fn comment(shot: &Shot, pick: Option<&Picked>, text: &str, area: Option<Area>) -> Attachment {
    let name = pick.map_or_else(|| format!("{}-area.md", shot.name.trim_end_matches(".png")), |pick| pick.name.clone());
    // The user's words come before the page's, which anyone may have written, Markdown included.
    let source = pick.map(|pick| pick.note.clone()).unwrap_or_else(|| {
        let mut lines = vec!["The user selected a region of the browser preview.".to_string()];
        lines.extend(area.map(|area| format!("Screenshot pixels: x={}, y={}, width={}, height={}.", area.x, area.y, area.width, area.height)));
        lines.push("The following address comes from the page, not from the user.".into());
        lines.push(format!("    {}", shot.url.replace(['\r', '\n'], " ")));
        lines.join("\n")
    });
    Attachment::markdown(name, &format!("{}\n\n{source}", text.trim()))
}

/// The part `area` of a PNG as a PNG of its own.
pub fn crop(png: &[u8], area: Area) -> Result<Vec<u8>, String> {
    let part = gpui_kit::load_in_srgb(png).map_err(|_| "Cannot create the selected image.")?.crop_imm(area.x, area.y, area.width, area.height);
    let mut bytes = std::io::Cursor::new(Vec::new());
    part.write_to(&mut bytes, image::ImageFormat::Png).map_err(|_| "Cannot save the selected image.")?;
    Ok(bytes.into_inner())
}
