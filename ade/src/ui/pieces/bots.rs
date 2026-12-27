//! The bots' pages and their panel over the bots of `web/look/pieces/bots/kept.ts`, which the harness puts in the home.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Window, div, px};

use crate::ui::bots::prefs::{self, Layout};
use crate::ui::bots::{BotsPage, Listed, panel};
use crate::ui::nav::BotPlace;

fn shows(place: BotPlace, window: &mut Window, cx: &mut App) -> AnyElement {
    let page: Entity<BotsPage> = window.use_keyed_state("page", cx, |window, cx| BotsPage::new(place, window, cx));
    div().size_full().child(page).into_any_element()
}

pub fn inbox(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Inbox, window, cx)
}

pub fn work(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Work, window, cx)
}

pub fn calendar(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Calendar, window, cx)
}

pub fn bot(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Bot("ana".into(), None), window, cx)
}

pub fn memory(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Bot("ana".into(), Some("memory".into())), window, cx)
}

pub fn form(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Edit(Some("ana".into()), None), window, cx)
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Edit(None, None), window, cx)
}

pub fn room(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Room("r".into()), window, cx)
}

pub fn import(window: &mut Window, cx: &mut App) -> AnyElement {
    shows(BotPlace::Import(String::new()), window, cx)
}

fn listed(layout: Layout, window: &mut Window, cx: &mut App) -> AnyElement {
    if prefs::get(cx).layout != layout {
        prefs::change(|prefs| prefs.layout = layout, cx);
    }
    div().w(px(256.)).h_full().children(panel(&Listed::default(), None, window, cx)).into_any_element()
}

pub fn faces(window: &mut Window, cx: &mut App) -> AnyElement {
    listed(Layout::Faces, window, cx)
}

pub fn rows(window: &mut Window, cx: &mut App) -> AnyElement {
    listed(Layout::Rows, window, cx)
}
