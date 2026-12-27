use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::button::{Button, Size, Variant};

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let variants = [("primary", Variant::Primary), ("secondary", Variant::Secondary), ("ghost", Variant::Ghost), ("danger", Variant::Danger)];
    let row = |id: &'static str, build: &dyn Fn(Button) -> Button| {
        div().flex().items_center().gap(px(12.)).children(variants.map(|(name, variant)| build(Button::new((id, variant as usize)).variant(variant)).label(name)))
    };
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(12.))
        .p(px(24.))
        .child(row("sm", &|button| button.size_of(Size::Sm)))
        .child(row("md", &|button| button))
        .child(row("lg", &|button| button.size_of(Size::Lg)))
        .child(row("off", &|button| button.disabled(true)))
        .child(row("icon", &|button| button.icon("plus", 16.)))
        .child(Button::new("square").variant(Variant::Ghost).name("Settings").size(px(32.)).p_0().rounded(px(8.)).icon("settings", 16.))
        .into_any_element()
}
