use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::badge::{Badge, Tone};

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let tones = [("neutral", Tone::Neutral), ("success", Tone::Success), ("info", Tone::Info), ("warning", Tone::Warning), ("danger", Tone::Danger)];
    let row = || div().flex().items_center().gap(px(12.));
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(12.))
        .p(px(24.))
        .child(row().children(tones.map(|(name, tone)| Badge::new(("sm", tone as usize), name).tone(tone).small())))
        .child(row().children(tones.map(|(name, tone)| Badge::new(("md", tone as usize), name).tone(tone))))
        .child(row().children(["12", "Set by policy", "3 of 14", "Not installed yet"].map(|text| Badge::new(text, text).small())))
        .into_any_element()
}
