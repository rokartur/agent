//! What is left of an account's limits, as bars (`LimitBars` of `provider-detail.tsx`).

use ade_core::event::Limits;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Hsla, Role, Window, div, px, relative};

use super::model::{Tone, format_reset, limit_tone, used_percent, window_name};
use super::parts::quiet;
use crate::look::{fade, look, text};
use crate::prefs;
use crate::ui::usage::model::display;

/// The fill of a state, as a bar or a dot has it.
pub fn fill(tone: Tone, neutral: f32, cx: &App) -> Hsla {
    let look = look(cx);
    match tone {
        Tone::Neutral => fade(look.foreground, neutral),
        Tone::Success => look.success,
        Tone::Info => look.info,
        Tone::Warning => look.warning,
        Tone::Danger => look.danger,
    }
}

/// The allowance for each window of `limits`, as a meter with its reset, and the credits.
pub fn bars(limits: &Limits, now: i64, _: &mut Window, cx: &mut App) -> AnyElement {
    let show_used = prefs::get(cx).usage_limits_show_used;
    let rows = limits.windows.iter().enumerate().map(|(at, limit)| {
        let used = used_percent(limit);
        let shown = display(used.into(), show_used);
        let (name, reset) = (window_name(&limit.window), format_reset(limit.resets_at, now));
        let label = if reset.is_empty() { shown.label.clone() } else { format!("{} · {reset}", shown.label) };
        let head = text(div(), 400, 12., 16.)
            .flex()
            .items_center()
            .gap(px(8.))
            .child(text(div(), 500, 12., 16.).child(name.clone()))
            .child(div().ml_auto().text_color(look(cx).text_secondary).child(label));
        let meter = div()
            .id(("limit", at))
            .role(Role::ProgressIndicator)
            .aria_label(name)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value(shown.width)
            .aria_value(shown.label)
            .h(px(6.))
            .overflow_hidden()
            .rounded_full()
            .bg(fade(look(cx).foreground, 0.1))
            .child(div().h_full().rounded_full().w(relative(shown.width as f32 / 100.)).bg(fill(limit_tone(used), 0.6, cx)));
        div().flex().flex_col().gap(px(4.)).child(head).child(meter)
    });
    let credits = (!limits.credits.is_empty()).then(|| quiet(format!("Credits: {}", limits.credits), cx));
    div().flex().flex_col().gap(px(10.)).children(rows.collect::<Vec<_>>()).children(credits).into_any_element()
}
