//! One control alone in a window, to hold it against the web's: `ADE_PIECE=button`, and `LOOK=pieces web/look/run.sh`.
//! A page here is the twin of `web/look/pieces/<name>.tsx`, which shows the same variants at the same places.

mod alert;
mod badge;
mod button;
mod checkbox;
mod code_viewer;
mod combobox;
mod command_palette;
mod context_menu;
mod desktop_about;
mod desktop_dialogs;
mod dialog;
mod dropdown_menu;
mod empty_state;
mod hover_card;
mod input;
mod kbd;
mod keys_settings;
mod keys_sheet;
mod markdown;
mod memory_editor;
mod menu;
mod popover;
mod radio_cards;
mod scroll_area;
mod search_field;
mod segmented_control;
mod select;
mod skeleton;
mod split_bar;
mod streaming;
mod switch;
mod tabs;
mod text_shimmer;
mod textarea;
mod toast_stack;
mod tooltip;
mod tree_view;
mod type_scale;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, SharedString, Window};

type Page = fn(&mut Window, &mut App) -> AnyElement;

const PAGES: &[(&str, Page)] = &[
    ("alert", alert::page),
    ("badge", badge::page),
    ("button", button::page),
    ("checkbox", checkbox::page),
    ("code_viewer", code_viewer::page),
    ("combobox", combobox::page),
    ("command_palette", command_palette::page),
    ("context_menu", context_menu::page),
    ("desktop_about", desktop_about::page),
    ("desktop_dialogs", desktop_dialogs::page),
    ("dialog", dialog::page),
    ("dropdown_menu", dropdown_menu::page),
    ("empty_state", empty_state::page),
    ("hover_card", hover_card::page),
    ("input", input::page),
    ("kbd", kbd::page),
    ("keys_settings", keys_settings::page),
    ("keys_sheet", keys_sheet::page),
    ("markdown", markdown::page),
    ("memory_editor", memory_editor::page),
    ("menu", menu::page),
    ("popover", popover::page),
    ("radio_cards", radio_cards::page),
    ("scroll_area", scroll_area::page),
    ("search_field", search_field::page),
    ("segmented_control", segmented_control::page),
    ("select", select::page),
    ("skeleton", skeleton::page),
    ("split_bar", split_bar::page),
    ("streaming", streaming::page),
    ("switch", switch::page),
    ("tabs", tabs::page),
    ("text_shimmer", text_shimmer::page),
    ("textarea", textarea::page),
    ("toast_stack", toast_stack::page),
    ("tooltip", tooltip::page),
    ("tree_view", tree_view::page),
    ("type_scale", type_scale::page),
];

pub struct Piece(Option<Page>, SharedString);

impl Piece {
    pub fn new(name: String) -> Piece {
        Piece(PAGES.iter().find(|(of, _)| *of == name).map(|(_, page)| *page), name.into())
    }
}

impl Render for Piece {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Piece>) -> impl IntoElement {
        let page = match self.0 {
            Some(page) => page(window, cx),
            None => format!("No piece {}", self.1).into_any_element(),
        };
        super::root(cx).child(page)
    }
}
