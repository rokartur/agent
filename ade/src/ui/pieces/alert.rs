use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Role, Window, div, px};

use crate::ui::kit::alert::{Alert, Tone};
use crate::ui::kit::button::{Button, Size, Variant};

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let alert = |id: &'static str, tone| {
        Alert::new(id, tone)
            .title("Nothing was changed")
            .description("Changes that write it are refused until it is fixed, so nothing in it is lost.")
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(24.))
        .child(alert("info", Tone::Info))
        .child(alert("success", Tone::Success).child(Button::new("dismiss").variant(Variant::Ghost).size_of(Size::Sm).label("Dismiss")))
        .child(alert("warning", Tone::Warning).child(Button::new("on").variant(Variant::Secondary).size_of(Size::Sm).label("Turn on")))
        .child(alert("danger", Tone::Danger))
        .child(Alert::new("untitled", Tone::Warning).role(Role::Status).description("The saved answers cannot be used as they are."))
        .child(
            Alert::new("device", Tone::Danger)
                .title("The device did not answer")
                .description(
                    "It was asked to start and has not said that it did for more than two minutes, so this window stopped waiting. Try to start it again.",
                )
                .on_dismiss("Dismiss device error", |_, _| {}),
        )
        .into_any_element()
}
