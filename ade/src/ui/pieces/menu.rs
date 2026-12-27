use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::button::Button;
use crate::ui::kit::menu::{Item, Menu};

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let menu = Menu::new("menu").trigger(|trigger| Button::new("more").label("More").track_focus(&trigger.focus)).content(|items, _, _| {
        items
            .label("Session")
            .item(Item::new("Rename").icon("pencil").shortcut("⇧⌘R"))
            .item(Item::new("Copy link").icon("copy").disabled(true))
            .item(Item::new("Show details").checked(true))
            .item(Item::new("Show archived").checked(false))
            .submenu(Item::new("Sort by"), |items, _, _| items.items(["Last used", "Name"].map(Item::new)))
            .separator()
            .item(Item::new("Delete").icon("delete").danger())
    });
    div().flex().items_start().p(px(24.)).child(menu).into_any_element()
}
