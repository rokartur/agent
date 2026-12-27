//! Image annotation before sending: rectangles and arrows drawn on a canvas in a web view, saved as a new PNG.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;

use crate::ui::browser::{HtmlFrame, PageEvent};

const PAGE: &str = include_str!("annotate.html");

/// Opens a dialog to draw on `image`. Done writes the drawing to `out`, closes the dialog and calls `done` with it.
pub fn open(image: &Path, out: PathBuf, window: &mut Window, cx: &mut App, done: impl Fn(PathBuf, &mut Window, &mut App) + 'static) -> Result<(), String> {
    let bytes = std::fs::read(image).map_err(|error| format!("Cannot read {}: {error}", image.display()))?;
    let mime = crate::session::image_mime(&image.to_string_lossy()).ok_or_else(|| format!("{} is not an image", image.display()))?;
    let html = PAGE.replace("__IMAGE__", &format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)));
    let (events, received) = async_channel::unbounded();
    let frame = cx.new(|_| HtmlFrame::with_events(html, events));
    // Ends when the dialog closes: the page drops its end of the channel.
    window
        .spawn(cx, async move |cx| {
            while let Ok(event) = received.recv().await {
                let PageEvent::Message(body) = event else { continue };
                let saved = save(&body, &out);
                let _ = cx.update(|window, cx| match saved {
                    Ok(()) => {
                        window.close_dialog(cx);
                        done(out.clone(), window, cx);
                    }
                    Err(error) => window.push_notification(Notification::error(error), cx),
                });
            }
        })
        .detach();
    window.open_dialog(cx, move |dialog, _, _| dialog.title("Annotate").w(px(960.)).child(div().h(px(600.)).child(frame.clone())));
    Ok(())
}

/// Writes the PNG of the page's `{"annotated": "data:image/png;base64,..."}` message to `out`.
fn save(message: &str, out: &Path) -> Result<(), String> {
    let message: serde_json::Value = serde_json::from_str(message).map_err(|error| format!("Cannot read the drawing: {error}"))?;
    let data = message["annotated"].as_str().and_then(|url| url.strip_prefix("data:image/png;base64,")).ok_or("The drawing is not a PNG")?;
    let png = base64::engine::general_purpose::STANDARD.decode(data).map_err(|error| format!("Cannot read the drawing: {error}"))?;
    std::fs::write(out, png).map_err(|error| format!("Cannot write {}: {error}", out.display()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_pages_png_lands_in_the_file_and_anything_else_is_refused() {
        let out = std::env::temp_dir().join(format!("ade-annotate-{}.png", std::process::id()));
        super::save(r#"{"annotated": "data:image/png;base64,iVBORw0KGgo="}"#, &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"\x89PNG\r\n\x1a\n");
        assert!(super::save(r#"{"annotated": "data:image/jpeg;base64,AAAA"}"#, &out).is_err());
        assert!(super::save("not json", &out).is_err());
    }
}
