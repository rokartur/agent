use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::{look, text};
use crate::ui::kit::native_check::NativeCheck;

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let live = window.use_keyed_state("live state", cx, |_, _| false);
    let on = *live.read(cx);
    let row = || div().flex().items_center().gap(px(12.));
    let still = |id: &'static str, name: &'static str, on: bool| NativeCheck::new(id, name, on, |_, _, _| ());
    let color = look(cx).foreground;
    let staged = |id: &'static str, name: &'static str, on: bool| still(id, name, on).side(14.).accent(color);
    text(div(), 400, 14., 20.)
        .flex()
        .flex_col()
        .items_start()
        .gap(px(12.))
        .p(px(24.))
        .child(
            row()
                .child(NativeCheck::new("live", "Live", on, move |on, _, cx| {
                    live.update(cx, |live, cx| {
                        *live = on;
                        cx.notify();
                    })
                }))
                .child(still("off", "Off", false))
                .child(still("on", "On", true))
                .child(still("some", "Some", false).indeterminate(true))
                .child(still("no", "Off, disabled", false).disabled(true))
                .child(still("yes", "On, disabled", true).disabled(true))
                .child(still("part", "Some, disabled", false).indeterminate(true).disabled(true)),
        )
        .child(still("worktree", "Create a worktree", true).label("Create a worktree"))
        .child(still("servers", "Use global servers", false).items_start().label("Use global servers"))
        .child(still("lines", "Keep empty lines", false).inline().label("Keep empty lines"))
        .child(
            row()
                .child(staged("staged", "Staged", true))
                .child(staged("unstaged", "Unstaged", false))
                .child(staged("staged-off", "Staged, disabled", true).disabled(true))
                .child(staged("unstaged-off", "Unstaged, disabled", false).disabled(true)),
        )
        .into_any_element()
}
