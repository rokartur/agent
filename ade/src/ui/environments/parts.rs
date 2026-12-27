//! The few shapes every page and dialog here is made of, in the web's own classes.

use std::time::Duration;

use gpui_kit::base::SelectableText;
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, App, Div, ElementId, Role, SharedString, Stateful, Transformation, Window, div, percentage, px};

use crate::look::{look, mono_family, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::Dialog;

/// `text-sm`.
pub fn sm() -> Div {
    text(div(), 400, 14., 20.)
}

/// `text-xs`.
pub fn xs() -> Div {
    text(div(), 400, 12., 16.)
}

/// `text-xs text-secondary`: what explains the thing above it.
pub fn note(words: impl Into<SharedString>, cx: &App) -> Div {
    xs().text_color(look(cx).text_secondary).child(words.into())
}

/// Text to select and copy.
pub fn words(id: impl Into<ElementId>, words: impl Into<SharedString>, cx: &App) -> SelectableText {
    SelectableText::new(id, words).selection_color(look(cx).selection)
}

/// What went wrong, read out at once.
pub fn problem(id: impl Into<ElementId>, said: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let said = said.into();
    sm().id(id).role(Role::Alert).aria_label(said.clone()).min_w_0().text_color(look(cx).danger).child(words("words", said, cx))
}

/// `font-mono text-xs`.
pub fn code(id: impl Into<ElementId>, line: impl Into<SharedString>, cx: &App) -> Div {
    xs().min_w_0().font_family(mono_family(cx)).child(words(id, line, cx))
}

/// A line that says what goes on, read out when nothing else is.
pub fn status(id: impl Into<ElementId>, line: Div) -> Stateful<Div> {
    line.id(id).role(Role::Status)
}

/// The buttons at the end of a dialog.
pub fn footer() -> Div {
    div().flex().flex_wrap().items_center().justify_end().gap(px(8.))
}

pub fn small(id: impl Into<ElementId>, variant: Variant, label: impl Into<SharedString>) -> Button {
    Button::new(id).variant(variant).size_of(Size::Sm).label(label)
}

/// A titled part of a page, with what turns it on or off beside its title.
#[derive(IntoElement)]
pub struct Section {
    id: ElementId,
    title: SharedString,
    description: SharedString,
    control: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl Section {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, description: impl Into<SharedString>) -> Section {
        Section { id: id.into(), title: title.into(), description: description.into(), control: None, children: Vec::new() }
    }

    pub fn control(mut self, control: impl IntoElement) -> Section {
        self.control = Some(control.into_any_element());
        self
    }
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Section {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let words = div().flex_1().min_w_0().child(text(div(), 500, 14., 20.).child(self.title.clone())).child(note(self.description, cx));
        div()
            .id(self.id)
            .role(Role::Region)
            .aria_label(self.title)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().items_start().gap(px(12.)).child(words).children(self.control))
            .children(self.children)
    }
}

/// `rounded-md border border-border`: the frame of a row or a form in a page.
pub fn framed(cx: &App) -> Div {
    div().rounded(radius::MD).border_1().border_color(look(cx).border)
}

/// A name that ends in an ellipsis where the row does.
pub fn truncated(words: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(words.into())
}

/// The icons a computer can carry on this device, each with its glyph.
pub const ICONS: [(&str, &str); 7] =
    [("laptop", "laptop"), ("desktop", "monitor"), ("server", "hard-drive"), ("cloud", "cloud"), ("terminal", "square-terminal"), ("home", "house"), ("box", "package")];

/// The icon `name`, or the one its kind gets when none was picked.
pub fn environment_icon(name: &str, fallback: &str, size: f32) -> Icon {
    let glyph = |name: &str| ICONS.iter().find(|(icon, _)| *icon == name).map(|(_, glyph)| *glyph);
    icon(glyph(name).or_else(|| glyph(fallback)).unwrap_or("monitor"), size)
}

/// `w-[…rem] max-w-[94vw]`: the width of a dialog in rem of 16 px.
pub fn wide(dialog: Dialog, rem: f32, window: &Window) -> Dialog {
    dialog.w(px(rem * 16.)).max_w(window.viewport_size().width * 0.94)
}

/// `animate-spin`: a turn a second.
pub fn turning(name: &str, size: f32) -> impl IntoElement {
    let turn = Animation::new(Duration::from_secs(1)).repeat();
    icon(name, size).with_animation("turning", turn, |icon, done| icon.transform(Transformation::rotate(percentage(done.clamp(0., 1.)))))
}
