//! A file beside a text: `Attachment` of `@rokartur/ui/prompt-input`, for the message, a waiting message and an answer.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::Duration;

use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Global, Image, ImageFormat, ImageSource, ImgResourceLoader, ObjectFit, Role, SharedString, Window, div, img, px, relative};

use super::attachments::{MediaKind, Sized, Source, media_kind, mime_for};
use crate::look::{duration, fade, look, radius, text};
use crate::ui::avif::{self, Avif};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::{focus_ring, focus_visible, motion, tabular, tooltip};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Done,
    Uploading(u8),
    Failed,
}

type Act = Rc<dyn Fn(&(), &mut Window, &mut App)>;

struct Action {
    name: SharedString,
    tip: Option<SharedString>,
    icon: &'static str,
    act: Act,
}

#[derive(IntoElement)]
pub struct FileCard {
    id: ElementId,
    name: SharedString,
    small: bool,
    state: State,
    description: Option<SharedString>,
    picture: Option<ImageSource>,
    icon: &'static str,
    open: Option<(SharedString, Act)>,
    actions: Vec<Action>,
    disabled: bool,
}

/// The pictures made of bytes, for as long as their file is somewhere: making one reads all of its bytes.
#[derive(Default)]
struct Pictures(HashMap<usize, (Weak<[u8]>, Arc<Image>)>);

impl Global for Pictures {}

/// What shows a picture file; None for any other.
pub fn picture(sized: &Sized, source: &Source, cx: &mut App) -> Option<ImageSource> {
    if media_kind(&sized.name, &sized.kind) != MediaKind::Image {
        return None;
    }
    let mime = mime_for(&sized.name, &sized.kind);
    let of_file = |path: std::path::PathBuf| if mime == avif::MIME { Avif::File(path).into() } else { path.into() };
    let bytes = match source {
        Source::Disk(path) => return Some(of_file(path.clone())),
        // A private session's file, until the host has given its bytes.
        Source::Draft(path) if path.starts_with("memory://") => return None,
        Source::Draft(path) => return Some(of_file(path.into())),
        Source::Bytes(bytes) if mime == avif::MIME => return Some(Avif::Bytes(bytes.clone()).into()),
        Source::Bytes(bytes) => bytes,
    };
    let at = bytes.as_ptr() as usize;
    let pictures = &mut cx.default_global::<Pictures>().0;
    if let Some((_, picture)) = pictures.get(&at).filter(|(of, _)| of.strong_count() > 0) {
        return Some(picture.clone().into());
    }
    let picture = Arc::new(Image::from_bytes(ImageFormat::from_mime_type(&mime)?, bytes.to_vec()));
    pictures.retain(|_, (of, _)| of.strong_count() > 0);
    pictures.insert(at, (Arc::downgrade(bytes), picture.clone()));
    Some(picture.into())
}

/// How many pixels wide a picture is, once it is read.
pub fn natural_width(picture: &ImageSource, window: &mut Window, cx: &mut App) -> Option<i32> {
    let drawn = match picture {
        ImageSource::Resource(resource) => window.use_asset::<ImgResourceLoader>(resource, cx)?.ok()?,
        ImageSource::Image(image) => image.clone().use_render_image(window, cx)?,
        ImageSource::Custom(read) => read(window, cx)?.ok()?,
        ImageSource::Render(image) => image.clone(),
    };
    Some(drawn.size(0).width.0)
}

/// `name` before its extension, and the extension when it is a short one: a long name is cut before it.
fn split(name: &str) -> Option<(&str, &str)> {
    let dot = name.rfind('.').filter(|dot| *dot > 0 && dot + 1 < name.len() && name.len() - dot <= 8)?;
    Some(name.split_at(dot))
}

impl FileCard {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> FileCard {
        FileCard { id: id.into(), name: name.into(), small: false, state: State::Done, description: None, picture: None, icon: "paperclip", open: None, actions: Vec::new(), disabled: false }
    }

    /// `size="xs"`.
    pub fn small(mut self) -> FileCard {
        self.small = true;
        self
    }

    pub fn state(mut self, state: State) -> FileCard {
        self.state = state;
        self
    }

    pub fn description(mut self, line: impl Into<SharedString>) -> FileCard {
        self.description = Some(line.into());
        self
    }

    pub fn picture(mut self, picture: Option<ImageSource>) -> FileCard {
        self.picture = picture;
        self
    }

    /// A click on the card, with its name for a screen reader.
    pub fn on_open(mut self, name: impl Into<SharedString>, open: impl Fn(&(), &mut Window, &mut App) + 'static) -> FileCard {
        self.open = Some((name.into(), Rc::new(open)));
        self
    }

    /// A button at its end.
    pub fn action(mut self, name: impl Into<SharedString>, tip: &'static str, icon: &'static str, act: impl Fn(&(), &mut Window, &mut App) + 'static) -> FileCard {
        self.actions.push(Action { name: name.into(), tip: (!tip.is_empty()).then(|| tip.into()), icon, act: Rc::new(act) });
        self
    }

    pub fn disabled(mut self, disabled: bool) -> FileCard {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for FileCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let own = |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let enter = |lasts| Transition::new(lasts).easing(motion::easing(motion::ENTER));
        let come = motion::along(motion::entering(own("enters"), false, duration::STANDARD, window, cx), duration::STANDARD, motion::ENTER);
        let clear = if self.picture.is_some() && self.state != State::Done { 0.6 } else { 1. };
        let clear = transition(own("clear"), clear, enter(duration::LAYOUT), window, cx);
        let sent = if let State::Uploading(percent) = self.state { Some(f32::from(percent.min(100)) / 100.) } else { None };
        let sent = sent.map(|sent| transition(own("sent"), sent, enter(Duration::from_millis(180)), window, cx));
        let wide = self.picture.as_ref().and_then(|picture| natural_width(picture, window, cx));
        let look = look(cx);
        let failed = self.state == State::Failed;
        let (corners, inset, gap, side, (x, y)) = if self.small { (gpui_kit::Pixels::from(radius::PANEL), 5., 6., 28., (6., 4.)) } else { (radius::SURFACE.into(), 7., 10., 32., (8., 6.)) };
        let (muted, danger, over, progress) = (look.surface_muted, look.danger, look.surface_muted, look.accent);
        let media = div()
            .flex()
            .flex_none()
            .size(px(side))
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(corners - px(inset))
            .bg(if failed { fade(danger, 0.1) } else { muted })
            .text_color(if failed { danger } else { look.foreground })
            .opacity(clear)
            .map(|media| match self.picture {
                Some(picture) => media.child(
                    div().id("picture").role(Role::Image).when_some(wide, |frame, wide| frame.data("natural-width", wide)).size_full().child(img(picture).size_full().object_fit(ObjectFit::Cover)),
                ),
                None => media.child(icon(self.icon, if self.small { 14. } else { 16. })),
            });
        let title = div().flex().max_w_full().min_w_0().font_weight(gpui_kit::FontWeight::MEDIUM);
        let title = match split(&self.name) {
            Some((base, extension)) => title.child(div().min_w_0().truncate().child(base.to_string())).child(div().flex_none().child(extension.to_string())),
            None => title.child(div().min_w_0().truncate().child(self.name.clone())),
        };
        let title = tooltip::tip(title.id("title"), self.name.clone());
        let color = if failed { danger } else { look.text_muted };
        let content = text(div(), 400, 12., 15.)
            .flex_1()
            .min_w_0()
            .child(title)
            .children(self.description.map(|line| text(div(), 400, 12., 16.).mt(px(2.)).min_w_0().text_color(color).font_features(tabular()).truncate().child(line)));
        let ring = (self.open.is_some() && focus_visible(&focus, window)).then(|| focus_ring(corners, 1., 1., cx));
        let state = match self.state {
            State::Failed => "error",
            State::Done => "done",
            _ => "uploading",
        };
        div()
            .id(self.id)
            .data("slot", "attachment")
            .data("state", state)
            .relative()
            .flex()
            .flex_none()
            .max_w_full()
            .min_w(px(160.))
            .items_center()
            .gap(px(gap))
            .px(px(x))
            .py(px(y))
            .rounded(corners)
            .border_1()
            .border_color(if failed { fade(danger, 0.3) } else { look.border })
            .bg(look.surface)
            .text_color(look.foreground)
            .transition_colors(duration::STANDARD)
            .when(come < 1., |card| card.scale(0.95 + 0.05 * come).fade(come))
            .when_some(self.open, |card, (name, open)| {
                // The card's own buttons stand beside this one, not in it.
                let whole = div().id("open").absolute().inset_0().track_focus(&focus.tab_stop(true)).role(Role::Button).aria_label(name).cursor_pointer();
                card.hover(move |style| style.bg(over)).child(whole.on_click(move |_, window, cx| open(&(), window, cx)))
            })
            .child(media)
            .child(content)
            .children((!self.actions.is_empty()).then(|| {
                let disabled = self.disabled;
                div().flex().flex_none().items_center().children(self.actions.into_iter().enumerate().map(move |(at, action)| {
                    let act = action.act;
                    let button =
                        Button::new(("action", at)).size_of(Size::Sm).variant(Variant::Ghost).name(action.name).size(px(24.)).min_h(px(24.)).p(px(0.)).icon(action.icon, 14.).disabled(disabled);
                    let button = if let Some(tip) = action.tip { button.tooltip(tip) } else { button };
                    button.on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        act(&(), window, cx)
                    })
                }))
            }))
            .when_some(sent, |card, sent| {
                // The bar runs along the bottom edge, inside the card's corners.
                let bar = div().absolute().bottom_0().left_0().h(px(2.)).w(relative(sent)).bg(progress);
                card.child(div().absolute().inset_0().overflow_hidden().rounded(corners).child(bar))
            })
            .children(ring)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_extension_stays_beside_a_cut_name() {
        assert_eq!(split("a photo.jpeg"), Some(("a photo", ".jpeg")));
        for whole in ["Makefile", ".env", "ends.", "a.longextension"] {
            assert_eq!(split(whole), None);
        }
    }
}
