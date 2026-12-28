use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::dropdown_menu::{Button, dropdown_menu};
use crate::ui::kit::menu::{Item, Items};

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let items = |items: Items, _: &mut Window, _: &mut App| {
        items
            .item(Item::new("Open in browser").icon("globe"))
            .item(Item::new("Copy").icon("copy").disabled(true))
            .item(Item::new("No icon"))
            .separator()
            .item(Item::new("Delete").icon("delete").danger())
    };
    div()
        .flex()
        .justify_between()
        .items_start()
        .p(px(24.))
        .child(dropdown_menu("recent").trigger(|trigger| Button::new("recent", "Recent", trigger)).content(items))
        .child(dropdown_menu("icon").trigger(|trigger| Button::new("icon", "With icon", trigger).icon("folder", 16.)).content(items))
        .into_any_element()
}
