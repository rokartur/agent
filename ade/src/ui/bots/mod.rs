//! Bots: their pages, their panel in the sidebar and what a conversation shows of its bot (`bots-*.ts*`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Empty, Window};

use super::nav::BotPlace;
use super::unbuilt::unbuilt;

unbuilt!(
    /// Page::Bots.
    BotsPage(place: BotPlace)
);

/// The bot of a session in the title bar, None for one without (`SessionBot`).
pub fn session_bot(_session: &str, _project: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// The bots on a pull request or an issue, and a way to order work on it (`ForgeBots`); None without bots.
pub fn on_item(_session: &str, _kind: super::nav::Forge, _number: u64, _title: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}
