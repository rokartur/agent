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
    let read = || image::load_from_memory_with_format(png, image::ImageFormat::Png);
    let part = read().map_err(|_| "Cannot create the selected image.")?.crop_imm(area.x, area.y, area.width, area.height);
    let mut bytes = std::io::Cursor::new(Vec::new());
    part.write_to(&mut bytes, image::ImageFormat::Png).map_err(|_| "Cannot save the selected image.")?;
    Ok(bytes.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot() -> Shot {
        Shot { name: "browser-2.png".into(), data: Arc::new([]), width: 100, height: 50, url: "https://example.test/\n# heading".into() }
    }

    #[test]
    fn the_notice_names_the_place_without_its_address() {
        assert_eq!(attached_element("button"), "Attached <button> to the message.");
        for (url, said) in [
            ("https://example.com:8443/path?token=secret", "Attached a screenshot of example.com:8443 to the message."),
            ("file:///tmp/site/index%20page.html", "Attached a screenshot of index page.html to the message."),
            ("not a url", "Attached a screenshot to the message."),
        ] {
            assert_eq!(attached_shot(url), said);
        }
    }

    #[test]
    fn a_drag_becomes_a_part_of_the_picture() {
        assert_eq!(area((87.5, 51.), (-10., 4.7), (100, 50)), Some(Area { x: 0, y: 4, width: 88, height: 46 }));
        assert_eq!(area((0., 0.), (1., 5.), (100, 50)), None);
        assert_eq!(area((100., 1.), (120., 20.), (100, 50)), None);
    }

    #[test]
    fn a_comment_starts_with_the_users_words_and_keeps_the_address_on_one_line() {
        let note = comment(&shot(), None, " Fix spacing ", Some(Area { x: 1, y: 2, width: 30, height: 40 }));
        let text = String::from_utf8(note.data.to_vec()).unwrap();
        assert_eq!((note.name.as_str(), note.kind), ("browser-2-area.md", "text/markdown"));
        assert!(text.starts_with("Fix spacing\n\n") && text.contains("x=1, y=2, width=30, height=40") && text.contains("    https://example.test/ # heading"), "{text}");
        let pick = Picked { element: Box::default(), note: "#item".into(), name: "element-button-2.md".into() };
        let note = comment(&shot(), Some(&pick), "Fix", None);
        assert_eq!((note.name.as_str(), &*note.data), ("element-button-2.md", "Fix\n\n#item".as_bytes()));
    }

    #[test]
    fn a_part_of_a_picture_is_a_picture() {
        let mut whole = image::RgbaImage::new(8, 6);
        whole.put_pixel(3, 2, image::Rgba([255, 0, 0, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        whole.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let part = crop(png.get_ref(), Area { x: 3, y: 2, width: 4, height: 3 }).unwrap();
        let part = image::load_from_memory(&part).unwrap().to_rgba8();
        assert_eq!((part.dimensions(), part.get_pixel(0, 0).0), ((4, 3), [255, 0, 0, 255]));
        assert!(crop(b"no picture", Area { x: 0, y: 0, width: 2, height: 2 }).is_err());
    }
}
