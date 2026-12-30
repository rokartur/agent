use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::switch::Switch;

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
                .gap(px(24.))
                .child(Switch::new("live", on).name("Live").on_change(move |on, _, cx| {
                    live.update(cx, |live, cx| {
                        *live = on;
                        cx.notify();
                    })
                }))
                .child(Switch::new("off", false).name("Off"))
                .child(Switch::new("on", true).name("On"))
                .child(Switch::new("no", false).name("Off, disabled").disabled(true))
                .child(Switch::new("yes", true).name("On, disabled").disabled(true)),
        )
        .child(Switch::new("client", true).label("Client access"))
        .child(Switch::new("network", false).label("Network access"))
        .child(Switch::new("policy", true).label("Set by policy").disabled(true))
        .into_any_element()
}
