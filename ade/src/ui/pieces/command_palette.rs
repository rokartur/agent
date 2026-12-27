use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::command_palette::{CommandPalette, Item, Rows};

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let actions = window
        .use_keyed_state("actions", cx, |window, cx| {
            let mut palette = CommandPalette::new(Rows::Actions, "Run a command...", window, cx).nested();
            let mut items = vec![
                Item::new("new", "New session").group("Session actions").shortcut(Some("⌘N")),
                Item::new("fork", "Fork session").group("Session actions").reason(Some("Open a session first.")),
                Item::new("agent", "agent").group("Projects").description(Some("/Users/me/Developer/agent")).opens(),
                Item::new("icons", "icons").group("Projects").description(Some("/Users/me/Developer/icons")).keywords(["svg"]),
                Item::new("settings", "Appearance").group("Settings"),
            ];
            items.extend((1..=8).map(|index| Item::new(format!("theme-{index}"), format!("Theme {index} (dark)")).group("Themes")));
            palette.set_items(items, cx);
            palette.set_warning(Some("Some sessions could not be searched.".into()), cx);
            palette
        })
        .clone();
    let sessions = window
        .use_keyed_state("sessions", cx, |window, cx| {
            let mut palette = CommandPalette::new(Rows::Plain, "Jump to a session...", window, cx);
            let items = ["Fix the sidebar", "Port the palette", "Release notes"].into_iter().enumerate();
            palette.set_items(items.map(|(index, label)| Item::new(index.to_string(), label).description(Some(format!("Working · agent / claude {index}")))).collect(), cx);
            palette
        })
        .clone();
    let lines = window
        .use_keyed_state("lines", cx, |window, cx| {
            let mut palette = CommandPalette::new(Rows::Lines, "Search the files...", window, cx);
            let items = [("a", "src/main.rs:12", "    ui::kit::install(cx);"), ("b", "src/ui/mod.rs:3", "pub mod kit; // the Kit of controls")];
            palette.set_items(items.map(|(id, label, line)| Item::new(id, label).description(Some(line))).into(), cx);
            palette
        })
        .clone();
    let column = || div().flex().flex_col().gap(px(24.)).w(px(576.));
    div().flex().items_start().gap(px(24.)).p(px(24.)).child(column().child(actions)).child(column().child(sessions).child(lines)).into_any_element()
}
