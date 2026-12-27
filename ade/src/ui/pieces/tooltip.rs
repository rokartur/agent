use gpui_kit::base::Placement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::{look, mono_family};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::tooltip::Tooltip;

pub fn page(_: &mut Window, cx: &mut App) -> AnyElement {
    let on = |name: &'static str, tooltip: Tooltip| {
        // A button brings the tooltip of its text; the others are on a frame of the button's size.
        tooltip.on(div().id(name).child(Button::new("button").variant(Variant::Secondary).label(name)))
    };
    let tokens = look(cx).tokens.clone();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(48.))
        .p(px(64.))
        .child(Button::new("short").variant(Variant::Secondary).label("Short").tooltip("Open the pull request"))
        .child(on("Long", Tooltip::text("The agent writes the title and the body from the commits, and asks before anything is sent").side(Placement::Bottom)))
        .child(on("Code", Tooltip::text("/usr/local/bin").break_all().side(Placement::Bottom).max_w(px(576.)).font_family(mono_family(cx))))
        .child(
            div().self_end().child(on(
                "Rich",
                Tooltip::rich(|_, cx| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child("Context"))
                        .child(div().text_color(look(cx).text_secondary).child("12,400 of 200,000 tokens"))
                })
                .side(Placement::Left)
                .max_w(px(320.))
                .px(px(8.))
                .py(px(4.))
                .border_color(tokens.border)
                .bg(tokens.surface_raised)
                .text_color(tokens.foreground),
            )),
        )
        .into_any_element()
}
