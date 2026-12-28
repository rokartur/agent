use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, px, transparent_black};

use crate::ui::kit::select::{Choice, Select};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let themes = || [Choice::new("system", "System"), Choice::new("light", "Light"), Choice::new("dark", "Dark"), Choice::new("contrast", "High contrast").disabled(true)];
    let mut select = |label: &'static str, value: &'static str| {
        let state = window.use_keyed_state(label, cx, |_, _| SharedString::from(value));
        let value = state.read(cx).clone();
        Select::new(label, label, value).on_change(move |value, _, cx| {
            state.update(cx, |state, cx| {
                *state = value.clone();
                cx.notify();
            })
        })
    };
    let theme = select("Theme", "light").options(themes()).labelled().description("Follows the system by default.");
    let short = select("Short", "system").options(themes()).w_auto().gap(px(4.)).px(px(8.));
    let many = select("Many", "").options((0..24).map(|index| Choice::new(index.to_string(), format!("Model {}", index + 1)))).w(px(176.));
    let off = select("Off", "dark").options(themes()).disabled(true).w(px(176.));
    let plain = select("Plain", "dark").options(themes()).min_h(px(24.)).border_0().bg(transparent_black()).px(px(6.)).text_size(px(12.)).line_height(px(16.));
    div().flex().flex_col().items_start().gap(px(16.)).p(px(24.)).child(div().w(px(240.)).child(theme)).child(short).child(many).child(off).child(plain).into_any_element()
}
