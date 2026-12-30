use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Window, div, px};

use crate::ui::kit::button::{Button, Size, Variant};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    // What changes when it is pressed: the first one's label, and whether the second one is at work.
    let state = window.use_keyed_state("changing", cx, |_, _| (false, false));
    let (saved, busy) = *state.read(cx);
    let turn = |of: fn(&mut (bool, bool))| {
        let state = state.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            state.update(cx, |state, cx| {
                of(state);
                cx.notify();
            })
        }
    };
    let changing = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(Button::new("save").label(if saved { "Remembered" } else { "Save" }).on_click(turn(|state| state.0 = !state.0)))
        .child(Button::new("refresh").variant(Variant::Secondary).label("Refresh").loading(busy).on_click(turn(|state| state.1 = !state.1)))
        .child(Button::new("turn").variant(Variant::Secondary).label("Turn").on_click(turn(|state| state.1 = !state.1)));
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
        .child(row("off", &|button| button.disabled(true)))
        .child(row("icon", &|button| button.icon("plus", 16.)))
        .child(changing)
        .child(Button::new("square").variant(Variant::Ghost).name("Settings").size(px(32.)).p_0().rounded(px(8.)).icon("settings", 16.))
        .into_any_element()
}
