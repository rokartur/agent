//! A project's own icon: a glyph, an emoji or a small picture instead of its monogram (`project-icon-picker.tsx`).

use std::path::PathBuf;
use std::sync::Arc;

use ade_host::sidebar::views;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Image, ImageFormat, ObjectFit, PathPromptOptions, SharedString, Subscription, Window, div, img, px};
use serde_json::{Map, Value};
use unicode_segmentation::UnicodeSegmentation as _;

use super::raw::{Details, Text, alert, row, small};
use crate::host;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::input::Input;

/// What an icon can be: `iconly:<name>` is kept, never the licensed picture.
const GLYPHS: [&str; 13] = ["folder", "bot", "bookmark", "camera", "cpu", "github", "globe", "heart", "layers", "palette", "pencil", "star", "zap"];

/// The preference that holds the icons, by the project's path.
const PREF: &str = "projectIcons";

fn icons(views: &Held<views::ViewsState>, cx: &App) -> Map<String, Value> {
    views.data(cx).and_then(|state| state.prefs[PREF].as_object().cloned()).unwrap_or_default()
}

/// The picture of a `data:` address.
fn picture(address: &str) -> Option<Arc<Image>> {
    let (kind, bytes) = address.strip_prefix("data:")?.split_once(";base64,")?;
    let format = ImageFormat::from_mime_type(kind)?;
    Some(Arc::new(Image::from_bytes(format, STANDARD.decode(bytes).ok()?)))
}

/// A project's icon in 16 px: its glyph, picture or emoji, else its first letters (`ProjectMark`).
// shortcut: the monogram has no color of its own here; the sidebar's `ProjectMark` takes its place once that area is in.
pub fn mark(label: &str, icon_of: Option<&str>, window: &mut Window, cx: &mut App) -> AnyElement {
    let tile = div().data("class", "sb-mark").flex().flex_none().items_center().justify_center().size(px(16.)).overflow_hidden().rounded(px(4.));
    if let Some(name) = icon_of.and_then(|icon| icon.strip_prefix("iconly:")).and_then(|name| GLYPHS.iter().find(|glyph| **glyph == name)) {
        return tile.data("glyph", name).bg(look(cx).surface_muted).child(icon(name, 16.)).into_any_element();
    }
    match icon_of {
        Some(address) if address.starts_with("data:") => {
            let of = address.to_string();
            let picture = window.use_keyed_state(SharedString::from(of.clone()), cx, |_, _| picture(&of)).read(cx).clone();
            tile.children(picture.map(|picture| {
                let picture = img(picture).size_full().object_fit(ObjectFit::Contain);
                div().id("picture").role(gpui_kit::Role::Image).data("src", address).size_full().child(picture)
            })).into_any_element()
        }
        Some(address) if ["/", "https:", "http:"].iter().any(|start| address.starts_with(start)) => tile.child(img(SharedString::from(address.to_string())).size_full().object_fit(ObjectFit::Contain)).into_any_element(),
        Some(emoji) => text(tile, 500, 13., 13.).child(emoji.to_string()).into_any_element(),
        None => {
            let letters: String = label.split(|char: char| !char.is_alphanumeric()).filter_map(|word| word.chars().next()).take(2).flat_map(char::to_uppercase).collect();
            text(tile, 500, 9., 9.).bg(look(cx).surface_muted).child(letters).into_any_element()
        }
    }
}

/// One emoji, whatever marks and joiners make it up.
fn is_emoji(symbol: &str) -> bool {
    let pictures = |char: char| {
        matches!(u32::from(char),
            0xa9 | 0xae | 0x203c | 0x2049 | 0x20e3 | 0x2122 | 0x2139 | 0x2194..=0x21aa | 0x231a..=0x23ff | 0x24c2 | 0x25aa..=0x25fe | 0x2600..=0x27bf | 0x2934..=0x2935
            | 0x2b05..=0x2b55 | 0x3030 | 0x303d | 0x3297 | 0x3299 | 0x1f000..=0x1faff)
    };
    symbol.graphemes(true).count() == 1 && symbol.chars().any(pictures)
}

const PICTURE_MAX: u64 = 2 * 1024 * 1024;

/// A picture file as a small static thumbnail; the file and what else it says are not kept.
fn thumbnail(path: &std::path::Path) -> Result<String, String> {
    let unread = |_| "This image could not be opened.".to_string();
    if std::fs::metadata(path).map_err(|error| error.to_string())?.len() > PICTURE_MAX {
        return Err("Choose an image up to 2 MB.".into());
    }
    let kind = path.extension().and_then(|kind| kind.to_str()).unwrap_or_default().to_lowercase();
    if !["png", "jpg", "jpeg", "webp", "ico", "gif"].contains(&kind.as_str()) {
        return Err("Choose a PNG, JPEG, WebP, ICO or GIF image.".into());
    }
    let picture = image::load_from_memory(&std::fs::read(path).map_err(|error| error.to_string())?).map_err(unread)?;
    let picture = picture.resize(64, 64, image::imageops::FilterType::CatmullRom).into_rgba8();
    let mut canvas = image::RgbaImage::new(64, 64);
    image::imageops::overlay(&mut canvas, &picture, i64::from(64 - picture.width()) / 2, i64::from(64 - picture.height()) / 2);
    let mut png = std::io::Cursor::new(Vec::new());
    canvas.write_to(&mut png, image::ImageFormat::Png).map_err(unread)?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(png.into_inner())))
}

enum Choice {
    Icon(String),
    File(PathBuf),
    Monogram,
}

pub struct IconPicker {
    project: String,
    label: String,
    views: Held<views::ViewsState>,
    emoji: Text,
    saving: bool,
    error: Option<SharedString>,
    _watching: Subscription,
}

impl IconPicker {
    pub fn new(project: String, label: String, window: &mut Window, cx: &mut Context<IconPicker>) -> IconPicker {
        let views = data::views(cx);
        let watching = query::watch(&views, cx);
        let emoji = Text::new("", "", window, cx, |picker: &mut IconPicker, event, value, _, cx| match event {
            InputEvent::PressEnter { .. } if is_emoji(value.trim()) => picker.save(Choice::Icon(value.trim().into()), cx),
            _ => cx.notify(),
        });
        IconPicker { project, label, views, emoji, saving: false, error: None, _watching: watching }
    }

    fn save(&mut self, choice: Choice, cx: &mut Context<IconPicker>) {
        if self.saving || self.views.data(cx).is_none() {
            return;
        }
        (self.saving, self.error) = (true, None);
        cx.notify();
        let (mut icons, project) = (icons(&self.views, cx), self.project.clone());
        let work = host::blocking(
            move |app| {
                match choice {
                    Choice::Icon(icon) => drop(icons.insert(project, icon.into())),
                    Choice::File(path) => drop(icons.insert(project, thumbnail(&path)?.into())),
                    Choice::Monogram => drop(icons.remove(&project)),
                }
                views::sidebar_views_set_pref(app.state(), PREF.into(), icons.into())
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let saved = work.await;
            let _ = this.update(cx, |picker, cx| {
                picker.saving = false;
                picker.error = saved.err().map(Into::into);
                query::invalidate(data::VIEWS, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_file(&mut self, cx: &mut Context<IconPicker>) {
        let picked = host::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None }, cx);
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            let _ = this.update(cx, |picker, cx| match picked.map(|paths| paths.into_iter().next()) {
                Ok(Some(path)) => picker.save(Choice::File(path), cx),
                Ok(None) => {}
                Err(error) => {
                    picker.error = Some(error.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn choices(&mut self, window: &mut Window, cx: &mut Context<IconPicker>) -> AnyElement {
        let off = self.saving || self.views.data(cx).is_none();
        let chosen = icons(&self.views, cx).get(&self.project).and_then(Value::as_str).map(String::from);
        let glyphs: Vec<_> = GLYPHS
            .iter()
            .map(|name| {
                let is = chosen.as_deref().and_then(|icon| icon.strip_prefix("iconly:")) == Some(*name);
                row(*name, format!("Use {name} icon"), is, false, window, cx)
                    .aria_toggled(is.into())
                    .disabled(off)
                    .w_auto()
                    .p(px(8.))
                    .child(icon(name, 16.))
                    .on_click(cx.listener(move |picker, _, _, cx| picker.save(Choice::Icon(format!("iconly:{name}")), cx)))
            })
            .collect();
        let symbol = self.emoji.value(cx).trim().to_string();
        let use_emoji = Button::new("use-emoji").variant(Variant::Secondary).label("Use emoji").disabled(off || !is_emoji(&symbol)).on_click(cx.listener(move |picker, _, _, cx| picker.save(Choice::Icon(symbol.clone()), cx)));
        let file = Button::new("icon-file").variant(Variant::Secondary).label("Choose file").disabled(off).on_click(cx.listener(|picker, _, _, cx| picker.choose_file(cx)));
        let monogram = Button::new("icon-monogram").variant(Variant::Ghost).label("Use monogram").disabled(off || chosen.is_none()).on_click(cx.listener(|picker, _, _, cx| picker.save(Choice::Monogram, cx)));
        div()
            .mt(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().flex_wrap().gap(px(4.)).children(glyphs))
            .child(div().flex().items_end().gap(px(8.)).child(Input::new(&self.emoji.state, "Emoji").labelled().disabled(off)).child(use_emoji))
            .child(div().flex().flex_wrap().gap(px(8.)).child(div().data("tag", "input").data("type", "file").child(file)).child(monogram))
            .children(self.error.clone().map(|error| alert("icon-failed", error, cx)))
            .into_any_element()
    }
}

impl Render for IconPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<IconPicker>) -> impl IntoElement {
        let chosen = icons(&self.views, cx).get(&self.project).and_then(Value::as_str).map(String::from);
        let mark = mark(&self.label, chosen.as_deref(), window, cx);
        let this = cx.entity();
        small(div()).data("testid", "project-icon-picker").child(Details::new("project-icon", "Project icon", move |window, cx| this.update(cx, |picker, cx| picker.choices(window, cx))).leading(mark))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_emoji_is_an_icon_and_a_letter_is_not() {
        for emoji in ["🦀", "👩‍💻", "🇵🇱", "1️⃣", "❤️"] {
            assert!(is_emoji(emoji), "{emoji}");
        }
        for text in ["", "a", "🦀🦀", "ab", "1"] {
            assert!(!is_emoji(text), "{text}");
        }
    }

    #[test]
    fn a_picture_becomes_a_small_square_and_other_files_are_refused() {
        let folder = std::env::temp_dir().join(format!("ade-icon-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let wide = folder.join("wide.png");
        image::RgbaImage::from_pixel(200, 100, image::Rgba([255, 0, 0, 255])).save(&wide).unwrap();
        let address = thumbnail(&wide).unwrap();
        let bytes = STANDARD.decode(address.strip_prefix("data:image/png;base64,").unwrap()).unwrap();
        let small = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!((small.width(), small.height()), (64, 64));
        assert_eq!((small.get_pixel(32, 5)[3], small.get_pixel(32, 32)[0]), (0, 255));
        std::fs::write(folder.join("notes.txt"), "text").unwrap();
        assert_eq!(thumbnail(&folder.join("notes.txt")), Err("Choose a PNG, JPEG, WebP, ICO or GIF image.".into()));
        std::fs::write(folder.join("broken.png"), "text").unwrap();
        assert_eq!(thumbnail(&folder.join("broken.png")), Err("This image could not be opened.".into()));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
