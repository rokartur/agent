//! Bots: their pages, their panel in the sidebar and what a conversation shows of its bot (`bots-*.ts*`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Empty, Stateful, Window};

use super::nav::BotPlace;
use super::unbuilt::unbuilt;
use crate::query::{self, Held};

unbuilt!(
    /// Page::Bots.
    BotsPage(place: BotPlace)
);

/// The bot of a session in the title bar, None for one without (`SessionBot`).
pub fn session_bot(_session: &str, _project: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// The bots with their sessions, jobs and rooms, for every view that shows some of them.
pub fn view(cx: &mut App) -> Held<ade_host::bots::View> {
    query::query("bots", ade_host::bots::bots_view, cx)
}

/// How the sidebar asks for its bots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    /// The sidebar's search.
    pub query: String,
    /// Only those with something new.
    pub unread: bool,
    /// The projects the list leaves out.
    pub hidden: Vec<String>,
    /// The bot whose session is open without a row of its own: its row stands for it.
    pub open: Option<String>,
    /// The list is grouped by project, so a project's bots are in its folder and not in the panel.
    pub by_project: bool,
}

/// The bots of each project, in the order of their rows (`projectBots`).
pub fn in_projects(_listed: &Listed, _: &mut App) -> Vec<(String, Vec<String>)> {
    Vec::new()
}

/// How many of the bots the search leaves have something new.
pub fn news(_listed: &Listed, _: &mut App) -> usize {
    0
}

/// The panel over the sidebar's list with the rooms under it (`BotsPanel`, `BotRooms`); `seen` is the sidebar's choice
/// between all and unread, which the panel places. None draws neither it nor the line under it.
pub fn panel(_listed: &Listed, _seen: Option<AnyElement>, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// A bot among its project's sessions (`ProjectBot`).
pub fn row(_bot: &str, _listed: &Listed, _: &mut Window, _: &mut App) -> AnyElement {
    Empty.into_any_element()
}

/// The figures of a folded project's bots (`Miniatures`).
pub fn miniatures(_project: &str, _listed: &Listed, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// A bot's figure, `size` pixels high (`Figure`).
pub fn figure(_avatar: u32, _size: f32, _: &App) -> AnyElement {
    Empty.into_any_element()
}

/// Lets a bot that is dragged land on `element`, a part of the sidebar's list that belongs to `project`
/// (`data-bot-place`). A thread that is dragged there is a `sidebar::Carried`.
pub fn lands_in_project(element: Stateful<Div>, _project: &str, _: &App) -> Stateful<Div> {
    element
}

/// Asks which bot takes the session (`GiveSession`).
pub fn give(_session: String, _title: String, _project: String, _: &mut Window, _: &mut App) {}
/// The bots on a pull request or an issue, and a way to order work on it (`ForgeBots`); None without bots.
pub fn on_item(_session: &str, _kind: super::nav::Forge, _number: u64, _title: &str, _: &mut Window, _: &mut App) -> Option<AnyElement> {
}
