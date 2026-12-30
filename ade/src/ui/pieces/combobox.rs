use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, px};

use crate::ui::kit::combobox::{Choice, Combobox};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let models = || (1..=14).map(|index| Choice::new(index.to_string(), format!("Model {index}")).keywords([format!("m{index}")]).disabled(index == 3));
    let mut combobox = |label: &'static str, value: &'static str| {
        let state = window.use_keyed_state(label, cx, |_, _| SharedString::from(value));
        let value = state.read(cx).clone();
        Combobox::new(label, label, value).options(models()).placeholder("Search").w(px(256.)).on_change(move |value, _, cx| {
            state.update(cx, |state, cx| {
                *state = value.clone();
                cx.notify();
            })
        })
    };
    let (empty, chosen, off) = (combobox("Empty", ""), combobox("Chosen", "2"), combobox("Off", "4").disabled(true));
    div().flex().flex_col().items_start().gap(px(16.)).p(px(24.)).child(off).child(empty).child(chosen).into_any_element()
}
