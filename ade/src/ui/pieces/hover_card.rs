use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::text;
use crate::ui::kit::button::Button;
use crate::ui::kit::hover_card::HoverCard;
use crate::ui::kit::overlay::Side;

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut card = |name: &'static str| {
        let focus = window.use_keyed_state(name, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        HoverCard::new(("card", name.len()), Button::new(name).track_focus(&focus).label(name)).focus(&focus).content(move |_, _| {
            div().child(text(div(), 500, 14., 20.).child(format!("About {name}"))).child(text(div(), 400, 12., 16.).child("The agent waits for an answer since this morning, in a worktree of its own."))
        })
    };
    div().flex().flex_col().items_start().gap(px(16.)).p(px(24.)).child(card("Beside").delay(350).side(Side::Right)).child(card("Session").delay(350)).into_any_element()
}
