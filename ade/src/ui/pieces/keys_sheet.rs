use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::keys;
use crate::ui::kit::button::Button;

/// The file of `web/look/pieces/keys_app.ts`.
pub const PATH: &str = "/home/.agents/app/keybindings.json";
const TEXT: &str = r#"{"ade::ToggleSidebar": "ctrl-shift-u", "ade::CommandPalette": null}"#;

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    keys::pretend(PATH, TEXT, window, cx);
    div().p(px(24.)).flex().items_start().child(Button::new("shortcuts").label("Shortcuts").on_click(|_, window, cx| keys::sheet(window, cx))).into_any_element()
}
