//! The gallery of the controls, for a look at them by themselves: `ADE_PIECE=button cargo run --features pieces` shows
//! one's variants in a window. Only a build with the `pieces` feature has it.

mod alert;
mod badge;
mod button;
mod checkbox;
mod code_viewer;
mod combobox;
mod context_menu;
mod date_field;
mod dialog;
mod dropdown_menu;
mod empty_state;
mod hover_card;
mod input;
mod kbd;
mod menu;
mod native_check;
mod popover;
mod radio_cards;
mod scroll_area;
mod search_field;
mod segmented_control;
mod select;
mod skeleton;
mod split_bar;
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
    ("context_menu", context_menu::page),
    ("date_field", date_field::page),
    ("dialog", dialog::page),
    ("dropdown_menu", dropdown_menu::page),
    ("empty_state", empty_state::page),
    ("hover_card", hover_card::page),
    ("input", input::page),
    ("kbd", kbd::page),
    ("menu", menu::page),
    ("native_check", native_check::page),
    ("popover", popover::page),
    ("radio_cards", radio_cards::page),
    ("scroll_area", scroll_area::page),
    ("search_field", search_field::page),
    ("segmented_control", segmented_control::page),
    ("select", select::page),
    ("skeleton", skeleton::page),
    ("split_bar", split_bar::page),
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
