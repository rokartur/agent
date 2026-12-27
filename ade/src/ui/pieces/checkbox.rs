use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::mono_family;
use crate::ui::kit::checkbox::Checkbox;

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let live = window.use_keyed_state("live state", cx, |_, _| false);
    let on = *live.read(cx);
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(12.))
        .p(px(24.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(Checkbox::new("live", on).name("Live").on_change(move |on, _, cx| {
                    live.update(cx, |live, cx| {
                        *live = on;
                        cx.notify();
                    })
                }))
                .child(Checkbox::new("off", false).name("Off"))
                .child(Checkbox::new("on", true).name("On"))
                .child(Checkbox::new("some", false).name("Some").indeterminate(true))
                .child(Checkbox::new("no", false).name("Off, disabled").disabled(true))
                .child(Checkbox::new("yes", true).name("On, disabled").disabled(true))
                .child(Checkbox::new("part", false).name("Some, disabled").indeterminate(true).disabled(true)),
        )
        .child(Checkbox::new("copy", true).label("Copy the session's files"))
        .child(Checkbox::new("delete", false).label("Delete the worktree").description("Its branch stays, with what was committed."))
        .child(
            Checkbox::new("main", false)
                .name("main only")
                .label_with(div().flex().gap(px(4.)).child(div().font_family(mono_family(cx)).child("main")).child("only")),
        )
        .into_any_element()
}
