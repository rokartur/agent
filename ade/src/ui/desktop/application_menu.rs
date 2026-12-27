//! What every window of the app does for the shell around it (`DesktopPopout` in `desktop-shell.tsx`, `desktop-paste.ts`):
//! "Paste as Text", the application menu off macOS, and the wait for a quiet moment of the star prompt.

use ade_host::desktop::menu::{Item, Platform};
use ade_host::desktop::{Desktop, application_menu, desktop_menu_popup, desktop_paste_text, menu_event};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Keystroke, KeyDownEvent, Modifiers, MouseDownEvent, ScrollEvent, Stateful, Subscription, Window, canvas, point, px};

use super::alt_tap::{AltTap, MENU_TOP};
use super::star;
use crate::host::{self, PasteAsText};
use crate::ui::OpenApplicationMenu;
use crate::ui::keys;
use crate::ui::kit::context_menu;
use crate::ui::kit::menu::{self, Items};
use crate::ui::kit::toast_stack::{Toast, show};

/// Adds what the shell needs to hear to the root of a window.
pub fn listens(root: Stateful<Div>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    // Keys with nothing focused come here, as they came to the page's body.
    let root = root
        .key_context("Body")
        .on_action(|_: &PasteAsText, window, cx| paste_as_text(window, cx))
        .on_action(|_: &OpenApplicationMenu, window, cx| open(window, cx))
        .capture_any_mouse_down(|_, _, cx| star::touched(cx))
        .capture_key_down(|_, _, cx| star::touched(cx));
    if host::app(cx).try_state::<Desktop>().is_none_or(|desktop| desktop.platform() == Platform::Macos) {
        return root;
    }
    let tap = window.use_keyed_state("alt-tap", cx, |_, _| AltTap::default());
    let (keys, up, changes, pointer) = (tap.clone(), tap.clone(), tap.clone(), tap.clone());
    // A click or a wheel turn anywhere, also where a view keeps it for itself.
    let hears = canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let (clicked, turned) = (pointer.clone(), pointer);
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                if phase.capture() {
                    clicked.update(cx, |tap, _| tap.disarm());
                }
            });
            window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                if phase.capture() {
                    turned.update(cx, |tap, _| tap.disarm());
                }
            });
        },
    );
    tap.update(cx, |tap, _| tap.active(window.is_window_active()));
    root.capture_key_down(move |event: &KeyDownEvent, _, cx| keys.update(cx, |tap, _| tap.key_down(&event.keystroke.key)))
        .capture_key_up(move |event, _, cx| up.update(cx, |tap, _| tap.key_up(&event.keystroke.key)))
        .on_modifiers_changed(move |event, window, cx| {
            if changes.update(cx, |tap, _| tap.modifiers(event.modifiers))
                && let Err(error) = desktop_menu_popup(host::caller(window, cx), host::state(cx), 0., f64::from(MENU_TOP))
            {
                show(Toast::error("The menu did not open").description(error), window, cx);
            }
        })
        .child(hears.absolute().size_0())
}

/// Hears the menu's "Paste as Text" for this window: the app waits for the answer before it pastes on its own.
pub fn hears_paste<V: 'static>(window: &mut Window, cx: &mut Context<V>) -> Subscription {
    host::on_in("desktop-menu", window, cx, |_, request: serde_json::Value, window, cx| {
        if request["action"] == "paste-as-text"
            && let Err(error) = desktop_paste_text(host::caller(window, cx), host::state(cx))
        {
            show(Toast::error("Could not paste as text").description(error), window, cx);
        }
    })
}

/// The clipboard's plain text goes into the focused field as if it were typed: no other paste handler sees it, so a large
/// block stays text instead of becoming an attachment, and nothing inspects or rewrites what was pasted.
fn paste_as_text(window: &mut Window, cx: &mut App) {
    let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()).filter(|text| !text.is_empty()) else { return };
    window.defer(cx, move |window, cx| {
        window.dispatch_keystroke(Keystroke { modifiers: Modifiers::none(), key: String::new(), key_char: Some(text) }, cx);
    });
}

/// The application menu under the title bar, as a lone Alt tap opens it off macOS.
fn open(window: &mut Window, cx: &mut App) {
    if host::app(cx).try_state::<Desktop>().is_none() {
        return;
    }
    let menus = application_menu(&host::app(cx));
    let content = move |items: Items, _: &mut Window, _: &mut App| {
        menus.iter().fold(items, |items, top| {
            let rows = top.items.clone();
            items.submenu(menu::Item::new(top.text.clone()), move |items, _, cx| add(items, &rows, cx))
        })
    };
    context_menu::open(point(px(0.), px(MENU_TOP)), content, window, cx);
}

/// The key a row shows: the user's own when a command does the same, else the menu's.
fn shortcut(item: menu::Item, name: &str, accelerator: Option<&str>, cx: &App) -> menu::Item {
    let key = match keys::menu_command(name) {
        Some(command) => keys::hint(command, cx),
        None => accelerator.map(|keys| keys.replace("CmdOrCtrl", "Ctrl").into()),
    };
    match key {
        Some(key) => item.shortcut(key),
        None => item,
    }
}

fn add(items: Items, rows: &[Item], cx: &App) -> Items {
    rows.iter().fold(items, |items, row| match row {
        Item::Separator => items.separator(),
        Item::Label(text) => items.item(menu::Item::new(text.clone()).disabled(true)),
        Item::Action { action, text, accelerator } => {
            let action = *action;
            items.item(shortcut(menu::Item::new(text.clone()), action.name(), accelerator.as_deref(), cx).on_select(move |_, cx| menu_event(&host::app(cx), action)))
        }
        // Only the menu bar of macOS has the system's own.
        Item::Native { .. } => items,
        Item::Submenu { text, items: rows } => {
            let rows = rows.clone();
            items.submenu(menu::Item::new(text.clone()), move |items, _, cx| add(items, &rows, cx))
        }
    })
}
