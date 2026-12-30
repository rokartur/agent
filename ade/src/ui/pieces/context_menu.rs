use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::look;
use crate::ui::kit::context_menu::context_menu;
use crate::ui::kit::menu::Item;

pub fn page(_: &mut Window, cx: &mut App) -> AnyElement {
    let file = div().w(px(200.)).h(px(40.)).bg(look(cx).surface_muted).child("File");
    let file = context_menu(file, |items, _, _| {
        items
            .item(Item::new("Open").icon("folder-open"))
            .item(Item::new("Pinned").checked(true))
            .item(Item::new("Without an icon"))
            .item(Item::new("Off").icon("copy").disabled(true))
            .item(Item::new("Delete").icon("delete").danger())
    });
    div().p(px(24.)).child(file).into_any_element()
}
