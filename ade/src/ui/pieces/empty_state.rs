use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::empty_state::EmptyState;

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(px(640.))
        .child(
            EmptyState::new("activity", "No activity yet")
                .icon(icon("inbox", 16.))
                .description(
                    "Codex and Claude Code report their limits while a session runs here, and Codex also writes them to its own files.",
                )
                .action(Button::new("open").variant(Variant::Secondary).size_of(Size::Sm).label("Open a session"))
                .action(Button::new("again").size_of(Size::Sm).label("Try again")),
        )
        .child(
            EmptyState::new("settings", "The settings of this computer could not be read and nothing below is what it seems to be")
                .icon(icon("triangle-alert", 24.))
                .description("Type an address, a search or a file path above.")
                .max_w(px(512.))
                .px(px(32.))
                .py(px(48.))
                .child(div().flex().justify_center().child(Button::new("retry").variant(Variant::Secondary).size_of(Size::Sm).label("Retry"))),
        )
        .into_any_element()
}
