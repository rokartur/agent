use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use super::keys_sheet::PATH;
use crate::ui::keys::{self, settings::KeysPage};

const TEXT: &str = r#"[
  {"key": "mod+shift+u", "command": "ade::ToggleSidebar", "when": "!terminalFocus && nowhere"},
  {"key": "mod+n", "command": "ade::GoBack"},
  {"key": "mod+zz", "command": "ade::GoForward"}
]"#;

/// The page in the settings' column, `.settings-scroll` and `.settings-column`.
pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    keys::pretend(PATH, TEXT, window, cx);
    let page = window.use_keyed_state("page", cx, KeysPage::new);
    let column = div().flex().flex_col().w_full().max_w(px(896.)).mx_auto().px(px(24.)).pt(px(24.)).pb(px(48.)).child(page);
    div().id("scroll").size_full().overflow_y_scroll().child(column).into_any_element()
}
