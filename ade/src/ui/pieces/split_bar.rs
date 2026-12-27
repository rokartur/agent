use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Hsla, Window, div, px};

use crate::look::{look, mix};
use crate::ui::kit::split_bar::{Segment, SplitBar};

fn segment(id: &'static str, label: &'static str, value: f64, color: Hsla) -> Segment {
    Segment { id: id.into(), label: label.into(), value, color }
}

pub fn page(_: &mut Window, cx: &mut App) -> AnyElement {
    let look = look(cx);
    let ink = |share| mix(look.foreground, share, look.background);
    let tokens = vec![
        segment("input", "Input", 1_240_000., ink(0.6)),
        segment("cache-read", "Cache read", 5_830_000., ink(0.3)),
        segment("cache-write", "Cache write", 412_000., ink(0.72)),
        segment("output", "Output", 96_000., ink(1.)),
    ];
    let money = vec![
        segment("claude", "Claude Code", 41.27, look.series_1),
        segment("codex", "Codex", 12.5, look.series_2),
        segment("gemini", "Gemini", 0.31, look.series_3),
    ];
    let compact = |value: f64| {
        let (scaled, unit) = if value >= 1e6 { (value / 1e6, "M") } else { (value / 1e3, "K") };
        format!("{}{unit}", (scaled * 10.).round() / 10.)
    };
    let percent = |share: f64| format!("{:.1}%", share * 100.);
    div()
        .flex()
        .flex_col()
        .gap(px(32.))
        .p(px(24.))
        .child(SplitBar::new("tokens", "Tokens by type", tokens, compact, percent))
        .child(SplitBar::new("money", "Share of priced spending", money, |value| format!("${value:.2}"), percent))
        .into_any_element()
}
