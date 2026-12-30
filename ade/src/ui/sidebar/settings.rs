//! The settings' control for the footer's entries, with T3 Code's names (`NavigationEntries` in `sidebar-settings.tsx`).
//! It reads the device's preferences and writes them itself; the settings place it and draw the sidebar's other rows.

use ade_host::sidebar::views::ViewsState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, ElementId, Render, SharedString, Subscription, Window, base, div, px};

use super::prefs::{ENTRIES, Entry, Prefs, key, set};
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::menu::{Align, Item, Menu, Trigger};
use crate::ui::kit::{focus_ring, focus_visible, tooltip};

/// The way back to the default, shown while something is off.
fn reset(name: &'static str, on: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut App) -> base::Button {
    let name = tr(name, cx);
    let id = ElementId::from(name.clone());
    let focus = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(px(4.), 0., 1., cx));
    let look = look(cx);
    let (over, front) = (look.surface_muted, look.foreground);
    let button = base::Button::new(id)
        .track_focus(&focus)
        .accessibility_label(name.clone())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded(px(4.))
        .text_color(look.text_muted)
        .hover(move |button| button.bg(over).text_color(front))
        .on_click(move |_, _, cx| on(cx))
        .child(icon("undo-2", 14.))
        .children(ring);
    tooltip::tip(button, name)
}

/// The footer's optional entries, each on or off on this device: the control of the settings' row "Navigation entries".
pub struct Navigation {
    views: Held<ViewsState>,
    _watch: Subscription,
}

impl Navigation {
    pub fn new(cx: &mut Context<Self>) -> Navigation {
        let views = data::views(cx);
        let watch = query::watch(&views, cx);
        Navigation { views, _watch: watch }
    }
}

impl Render for Navigation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = self.views.data(cx).map_or_else(Prefs::default, |views| Prefs::read(&views.prefs));
        let summary = SharedString::from(prefs.navigation_summary());
        let name = tr_with("Navigation entries: {summary}", &[("summary", &summary)], cx);
        let hidden = prefs.hidden_navigation;
        let back = (!hidden.is_empty()).then(|| reset("Show all navigation entries", |cx| store(&[], cx), window, cx));
        let trigger = move |trigger: Trigger| Opener { summary, name, open: trigger.open, focus: trigger.focus };
        let menu = Menu::new("navigation-entries").align(Align::End).trigger(trigger).content(move |items, _, cx| {
            items.items(ENTRIES.map(|entry| {
                let hidden = hidden.clone();
                let shows = !hidden.contains(&entry);
                Item::new(tr(entry.label(), cx)).checked(shows).stays_open().on_select(move |_, cx| {
                    let next: Vec<_> = hidden.iter().copied().filter(|each| *each != entry).chain(shows.then_some(entry)).collect();
                    store(&next, cx);
                })
            }))
        });
        div().flex().flex_none().items_center().gap(px(8.)).children(back).child(menu)
    }
}

fn store(hidden: &[Entry], cx: &mut App) {
    set(key::HIDDEN_NAVIGATION, hidden, cx);
}

/// `.sb-select-trigger`.
#[derive(IntoElement)]
struct Opener {
    summary: SharedString,
    name: SharedString,
    open: bool,
    focus: gpui_kit::FocusHandle,
}

impl RenderOnce for Opener {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = focus_visible(&self.focus, window).then(|| focus_ring(px(8.), 1., 1., cx));
        let look = look(cx);
        let over = look.surface_muted;
        text(base::Button::new("navigation-entries-trigger"), 400, 14., 20.)
            .track_focus(&self.focus)
            .accessibility_label(self.name)
            .aria_expanded(self.open)
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .min_w(px(160.))
            .h(px(32.))
            .px(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(look.border)
            .text_color(look.foreground)
            .hover(move |button| button.bg(over))
            .child(self.summary)
            .child(icon("chevron-down", 14.))
            .children(ring)
    }
}
