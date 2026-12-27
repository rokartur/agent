use ade_host::ipc::MemoryDocument;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::button::Button;
use crate::ui::settings::memory;

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let open = |window: &mut Window, cx: &mut App| {
        let content = "# Memory\n\n- Tests run with `cargo test`.\n- Commits are small.\n".into();
        let _ = memory::open("s1".into(), MemoryDocument { ticket: 1, title: None, path: "~/work/app/.agents/memory/MEMORY.md".into(), content }, window, cx);
    };
    div().p(px(24.)).flex().items_start().child(Button::new("memory").label("Memory").on_click(move |_, window, cx| open(window, cx))).into_any_element()
}
