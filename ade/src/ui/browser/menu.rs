//! The browser tab's ⋮ menu (`browser-menu.tsx`): its rows, their names and their order are T3 Code's (license in
//! web/public/licenses/t3-code-MIT.txt), then the app's own: the recent pages and the way to the start page.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, SharedString, Transformation, Window, div, px, size, transparent_black};

use super::keys::zoom_label;
use super::prefs::Appearance;
use crate::i18n::{tr, tr_with};
use crate::look::{duration, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::menu::{Item, Items};
use crate::ui::kit::tabular;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Find,
    Record,
    HardReload,
    DevTools,
    DeviceToolbar,
    ClearCookies,
    ClearCache,
    ClearHistory,
    StartPage,
    Appear(Appearance),
    /// One level in, one out, or back to 100%.
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Item {
        does: Action,
        label: &'static str,
        off: bool,
        shortcut: Option<&'static str>,
    },
    Appearance {
        off: bool,
    },
    Zoom {
        off: bool,
    },
    /// The profile the page's cookies and cache belong to.
    Profile(String),
    Separator,
}

/// What of a tab decides its menu.
#[derive(Clone, Debug, Default)]
pub struct Tab {
    /// The tab has a page. Without one only the recent pages can be cleared.
    pub opened: bool,
    pub dev_tools: bool,
    pub device_toolbar: bool,
    pub profile: Option<String>,
    /// An agent opened the tab, which has no start page to go back to.
    pub agent: bool,
    pub mac: bool,
}

pub fn entries(tab: &Tab) -> Vec<Entry> {
    let off = !tab.opened;
    let item = |does, label| Entry::Item { does, label, off, shortcut: None };
    let mut entries = vec![
        Entry::Item { does: Action::Find, label: "Find on page", off, shortcut: Some(if tab.mac { "⌘F" } else { "Ctrl+F" }) },
        item(Action::HardReload, "Hard reload"),
        item(Action::Record, "Record tab…"),
    ];
    if tab.dev_tools {
        entries.push(item(Action::DevTools, "Open DevTools"));
    }
    entries.extend([
        item(Action::DeviceToolbar, if tab.device_toolbar { "Hide device toolbar" } else { "Show device toolbar" }),
        Entry::Appearance { off },
        Entry::Separator,
        Entry::Zoom { off },
        Entry::Separator,
    ]);
    entries.extend(tab.profile.clone().map(Entry::Profile));
    entries.extend([
        item(Action::ClearCookies, "Clear cookies"),
        item(Action::ClearCache, "Clear cache"),
        Entry::Separator,
        Entry::Item { does: Action::ClearHistory, label: "Clear history", off: false, shortcut: None },
    ]);
    if !tab.agent {
        entries.push(item(Action::StartPage, "Start page"));
    }
    entries
}

pub fn appearance_label(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::System => "System",
        Appearance::Light => "Light",
        Appearance::Dark => "Dark",
    }
}

pub type Act = Rc<dyn Fn(Action, &mut Window, &mut App)>;

/// The rows of the open menu.
pub fn rows(items: Items, tab: &Tab, zoom: f64, appearance: Appearance, act: &Act, cx: &mut App) -> Items {
    entries(tab).into_iter().fold(items, |items, entry| match entry {
        Entry::Separator => items.separator(),
        Entry::Profile(name) => items.label(tr_with("Profile: {name}", &[("name", &name)], cx)),
        Entry::Item { does, label, off, shortcut } => {
            let act = act.clone();
            let item = Item::new(tr(label, cx)).disabled(off).on_select(move |window, cx| act(does, window, cx));
            items.item(match shortcut {
                Some(keys) => item.shortcut(keys),
                None => item,
            })
        }
        Entry::Appearance { off } => {
            let act = act.clone();
            items.submenu(Item::new(tr("Appearance", cx)).disabled(off), move |items, _, cx| {
                items.items(Appearance::ALL.map(|choice| {
                    let act = act.clone();
                    Item::new(tr(appearance_label(choice), cx)).checked(choice == appearance).on_select(move |window, cx| act(Action::Appear(choice), window, cx))
                }))
            })
        }
        // The row stays open while its buttons step the zoom; choosing the row itself does nothing.
        Entry::Zoom { off } => {
            let name = tr("Zoom", cx);
            let muted = look(cx).text_muted;
            let steps = div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(step("zoom-out", "Zoom out", "minus", Action::ZoomOut, off, act, cx))
                .child(text(div(), 400, 12., 16.).font_features(tabular()).min_w(px(48.)).text_center().text_color(muted).child(zoom_label(zoom)))
                .child(step("zoom-in", "Zoom in", "plus", Action::ZoomIn, off, act, cx))
                .child(step("zoom-reset", "Reset zoom", "rotate-cw", Action::ZoomReset, off, act, cx));
            items.item(Item::new(name.clone()).disabled(off).stays_open().justify_between().child(name).child(steps))
        }
    })
}

fn step(id: &'static str, label: &'static str, glyph: &str, does: Action, off: bool, act: &Act, cx: &App) -> impl IntoElement + use<> {
    let look = look(cx);
    let (muted, foreground, act) = (look.surface_muted, look.foreground, act.clone());
    let border = if does == Action::ZoomReset { transparent_black() } else { look.border_subtle };
    let name: SharedString = tr(label, cx);
    gpui_kit::base::Button::new(id)
        .accessibility_label(name)
        .disabled(off)
        .flex()
        .size(px(24.))
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .when(does != Action::ZoomReset, |button| button.border_1().border_color(border))
        .text_color(look.text_secondary)
        .when(off, |button| button.opacity(0.4))
        .hover(move |style| style.bg(muted).text_color(foreground))
        .transition_colors(duration::FAST)
        // The arrow of "again", turned to say "back".
        .child(if does == Action::ZoomReset { icon(glyph, 14.).transform(Transformation::scale(size(-1., 1.))) } else { icon(glyph, 14.) })
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            act(does, window, cx);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(tab: &Tab) -> Vec<String> {
        let name = |entry| match entry {
            Entry::Item { label, .. } => label.to_string(),
            Entry::Appearance { .. } => "Appearance".into(),
            Entry::Zoom { .. } => "Zoom".into(),
            Entry::Profile(name) => format!("Profile: {name}"),
            Entry::Separator => "—".into(),
        };
        entries(tab).into_iter().map(name).collect()
    }

    fn off(tab: &Tab) -> usize {
        entries(tab).iter().filter(|entry| matches!(entry, Entry::Item { off: true, .. } | Entry::Appearance { off: true } | Entry::Zoom { off: true })).count()
    }

    #[test]
    fn the_menu_has_t3_codes_rows_in_its_order_and_then_the_apps() {
        let tab = Tab { opened: true, dev_tools: true, profile: Some("Work".into()), mac: true, ..Tab::default() };
        let rows = [
            "Find on page",
            "Hard reload",
            "Record tab…",
            "Open DevTools",
            "Show device toolbar",
            "Appearance",
            "—",
            "Zoom",
            "—",
            "Profile: Work",
            "Clear cookies",
            "Clear cache",
            "—",
            "Clear history",
            "Start page",
        ];
        assert_eq!((labels(&tab), off(&tab)), (rows.map(String::from).to_vec(), 0));
        assert!(matches!(&entries(&tab)[0], Entry::Item { shortcut: Some("⌘F"), .. }));
        let plain = labels(&Tab { opened: true, device_toolbar: true, ..Tab::default() });
        assert!(plain.contains(&"Hide device toolbar".into()) && !plain.iter().any(|label| label == "Open DevTools" || label.starts_with("Profile")));
        assert!(!labels(&Tab { agent: true, ..tab }).contains(&"Start page".into()));
    }

    #[test]
    fn a_tab_without_a_page_can_only_forget_the_recent_ones() {
        let tab = Tab { dev_tools: true, ..Tab::default() };
        // Every row but the three lines and "Clear history".
        assert_eq!(off(&tab), entries(&tab).len() - 4);
    }
}
