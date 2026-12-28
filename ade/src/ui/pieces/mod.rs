//! One control alone in a window, to hold it against the web's: `ADE_PIECE=button`, and `LOOK=pieces web/look/run.sh`.
//! A page here is the twin of `web/look/pieces/<name>.tsx`, which shows the same variants at the same places.

mod alert;
mod annotate;
mod automations;
mod badge;
mod bots;
mod button;
mod checkbox;
mod client_access;
mod code_viewer;
mod combobox;
mod command_palette;
mod context_menu;
mod date_field;
mod desktop_about;
mod desktop_dialogs;
mod dialog;
mod diff_review;
mod dropdown_menu;
mod empty_state;
mod environments;
mod external_mcp;
mod fresh_start;
mod hover_card;
mod input;
mod kbd;
mod keys_settings;
mod keys_sheet;
mod linked_hosts;
mod markdown;
mod memory_editor;
mod menu;
mod popover;
mod projects;
mod radio_cards;
mod scroll_area;
mod search_field;
mod segmented_control;
mod select;
mod sidebar_parts;
mod sidebar_settings;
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
use gpui_kit::{AnyElement, App, Context, Entity, SharedString, Window, div, px};

type Page = fn(&mut Window, &mut App) -> AnyElement;

const PAGES: &[(&str, Page)] = &[
    ("alert", alert::page),
    ("annotate", annotate::page),
    ("badge", badge::page),
    ("bots_bot", bots::bot),
    ("bots_calendar", bots::calendar),
    ("bots_faces", bots::faces),
    ("bots_form", bots::form),
    ("bots_import", bots::import),
    ("bots_inbox", bots::inbox),
    ("bots_memory", bots::memory),
    ("bots_new", bots::new),
    ("bots_room", bots::room),
    ("bots_rows", bots::rows),
    ("bots_work", bots::work),
    ("button", button::page),
    ("checkbox", checkbox::page),
    ("client_access", client_access::page),
    ("code_viewer", code_viewer::page),
    ("combobox", combobox::page),
    ("command_palette", command_palette::page),
    ("context_menu", context_menu::page),
    ("date_field", date_field::page),
    ("desktop_about", desktop_about::page),
    ("desktop_dialogs", desktop_dialogs::page),
    ("dialog", dialog::page),
    ("diff_find", diff_review::find),
    ("diff_review", diff_review::page),
    ("diff_review_split", diff_review::split),
    ("dropdown_menu", dropdown_menu::page),
    ("empty_state", empty_state::page),
    ("environments", environments::page),
    ("external_mcp", external_mcp::page),
    ("fresh_start", fresh_start::page),
    ("hover_card", hover_card::page),
    ("input", input::page),
    ("kbd", kbd::page),
    ("keys_settings", keys_settings::page),
    ("keys_sheet", keys_sheet::page),
    ("linked_hosts", linked_hosts::page),
    ("markdown", markdown::page),
    ("markdown_blocks", markdown::blocks),
    ("markdown_kit", markdown::kit),
    ("memory_editor", memory_editor::page),
    ("menu", menu::page),
    ("popover", popover::page),
    ("project_scripts", projects::scripts),
    ("radio_cards", radio_cards::page),
    ("scheduled_tasks", automations::scheduled_tasks),
    ("scroll_area", scroll_area::page),
    ("search_field", search_field::page),
    ("segmented_control", segmented_control::page),
    ("select", select::page),
    ("sidebar_parts", sidebar_parts::page),
    ("sidebar_settings", sidebar_settings::page),
    ("skeleton", skeleton::page),
    ("split_bar", split_bar::page),
    ("streaming", streaming::page),
    ("switch", switch::page),
    ("tabs", tabs::page),
    ("task_form", automations::task_form),
    ("text_shimmer", text_shimmer::page),
    ("textarea", textarea::page),
    ("toast_stack", toast_stack::page),
    ("tooltip", tooltip::page),
    ("tree_view", tree_view::page),
    ("type_scale", type_scale::page),
    ("workflows", automations::workflows),
    ("worktree_jobs", projects::jobs),
];

pub struct Piece(Option<Page>, SharedString);

impl Piece {
    pub fn new(name: String) -> Piece {
        Piece(PAGES.iter().find(|(of, _)| *of == name).map(|(_, page)| *page), name.into())
    }
}

/// A page of the settings over `hold`'s answers, which are asked for first: the page shares them, not the host's.
fn answered<H: 'static, V: Render>(hold: impl FnOnce(&mut App) -> H, view: impl FnOnce(&mut Window, &mut App) -> Entity<V>, window: &mut Window, cx: &mut App) -> AnyElement {
    let kept = window.use_keyed_state("answered", cx, |window, cx| {
        let held = hold(cx);
        (view(window, cx), held)
    });
    let view = kept.read(cx).0.clone();
    div().p(px(24.)).w(px(720.)).child(view).into_any_element()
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
