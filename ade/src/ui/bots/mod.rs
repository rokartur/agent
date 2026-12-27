//! Bots: their pages, their panel in the sidebar and what a conversation shows of its bot (`bots-*.ts*`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Empty, Window};

use super::nav::BotPlace;
use super::unbuilt::unbuilt;

unbuilt!(
    /// Page::Bots.
    BotsPage(place: BotPlace)
);

/// The bot of a session in the title bar, an empty element for one without (`SessionBot`).
pub fn session_bot(_session: &str, _project: &str, _: &mut Window, _: &mut App) -> AnyElement {
    Empty.into_any_element()
}
