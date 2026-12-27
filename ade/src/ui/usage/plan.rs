//! What Agent shows for a Codex account on its ChatGPT connection: there are no speed tiers and no limit windows, so a
//! link to ChatGPT's own usage page stands in their place, as in T3 Code's ChatGptSharingControl and ChatGptUsageButton.

use ade_host::providers::SessionLimits;
use gpui_kit::prelude::*;
use gpui_kit::{App, Role, Window, div, px};

use super::parts::mark;
use crate::host;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::menu::{Item, Items};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible};

fn open_usage(window: &mut Window, cx: &mut App) {
    let opened = host::call(|app| async move { ade_host::providers::chatgpt::provider_chatgpt(app, String::new(), "usage".into()).await }, cx);
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = opened.await {
                let _ = cx.update(|window, cx| toast_stack::show(Toast::error(error), window, cx));
            }
        })
        .detach();
}

/// The limits of session `id`, asked for when `command` runs Codex' app server; its `chatgpt` says whether the thread is
/// on its account's ChatGPT connection.
pub fn limits(id: &str, command: &[String], cx: &mut App) -> Option<Held<SessionLimits>> {
    if !command.iter().any(|arg| arg == "app-server") {
        return None;
    }
    let of = id.to_string();
    Some(query::blocking(format!("session-limits/{id}/chatgpt"), move |app| ade_host::providers::session_limits(app, of.clone()), cx))
}

pub fn usage_button(cx: &App) -> Button {
    Button::new("chatgpt-usage").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Manage usage", cx)).icon("external-link", 14.).on_click(|_, window, cx| open_usage(window, cx))
}

/// The label that says why the speed options are missing, on hover, on focus and to a screen reader.
fn plan_label(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let notice = tr("Fast and Ultrafast are unavailable with this ChatGPT connection. Use an existing Codex CLI login for speed options your account supports.", cx);
    let focus = window.use_keyed_state("chatgpt-plan", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., 1., cx));
    let label = tr("Using ChatGPT plan", cx);
    let element = text(div(), 400, 12., 16.)
        .id("chatgpt-plan")
        .track_focus(&focus.clone().tab_stop(true))
        .role(Role::Group)
        .aria_label(label.clone())
        .aria_description(notice.clone())
        .relative()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_color(look(cx).text_muted)
        .child(mark("codex", 14., cx))
        .child(label)
        .children(ring);
    Tooltip::text(notice).focus(&focus).max_w(px(320.)).on(element)
}

/// Stands where a thread's limit bars would.
pub fn plan(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    div().flex().flex_wrap().items_center().justify_between().gap(px(8.)).px(px(10.)).child(plan_label(window, cx)).child(usage_button(cx))
}

/// The end of the model menu, where the speed options would be. The link is a menu item, so the arrow keys reach it.
pub fn plan_items(items: Items, window: &mut Window, cx: &mut App) -> Items {
    let label = div().px(px(8.)).py(px(4.)).child(plan_label(window, cx));
    items.separator().other(label).item(Item::new(tr("Manage usage", cx)).leading(icon("external-link", 14.)).on_select(open_usage))
}

/// The usage page's row: these accounts report no limits here.
pub fn shared_usage(cx: &App) -> impl IntoElement + use<> {
    text(div(), 400, 14., 20.)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_color(look(cx).text_secondary)
        .child(div().flex().items_center().gap(px(8.)).child(mark("codex", 16., cx)).child(tr("ChatGPT shared usage", cx)))
        .child(usage_button(cx))
}
