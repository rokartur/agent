use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::icons::icon;
use crate::ui::kit::kbd::Kbd;

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let row = || div().flex().items_center().gap(px(12.));
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(12.))
        .p(px(24.))
        .child(row().children(["l", "j", "1", "9", "0", "/", "enter", "alt+1", "alt+9", "mod+shift+p"].map(Kbd::new)))
        .child(
            row()
                .children(["esc", "tab", "backspace", "delete", "space", "up", "down", "left", "right", "pageup", "pagedown", "home", "end"].map(Kbd::new)),
        )
        .child(
            row()
                .child(div().flex().items_center().gap(px(2.)).children(["⌃", "⇧", "K"].map(Kbd::cap)))
                .child(Kbd::cap("/"))
                .child(Kbd::cap(icon("search", 12.))),
        )
        .into_any_element()
}
