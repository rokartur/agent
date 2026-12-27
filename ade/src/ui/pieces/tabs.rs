use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::look::look;
use crate::ui::kit::tabs::Tabs;

fn row(id: &'static str, tabs: &[&'static str], first: usize, off: Option<usize>, window: &mut Window, cx: &mut App) -> Tabs {
    let chosen = window.use_keyed_state(id, cx, |_, _| first);
    let now = *chosen.read(cx);
    tabs.iter()
        .enumerate()
        .fold(Tabs::new(id, tabs[0], now), |row, (index, tab)| row.tab(*tab, off == Some(index)))
        .content(format!("What {} shows", tabs[now]))
        .on_choose(move |index, _, cx| {
            chosen.update(cx, |chosen, cx| {
                *chosen = index;
                cx.notify();
            })
        })
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let secondary = look(cx).text_secondary;
    div()
        .flex()
        .flex_col()
        .gap(px(24.))
        .p(px(24.))
        .child(row("tasks", &["All", "Agents", "Commands"], 0, None, window, cx))
        .child(row("scope", &["Current workspace", "All workspaces", "Another"], 0, Some(2), window, cx).idle(secondary))
        .child(div().w(px(220.)).child(row("narrow", &["Everything", "Commands", "Agents", "Monitors", "Workflows"], 2, None, window, cx)))
        .into_any_element()
}
