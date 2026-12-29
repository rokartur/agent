//! Bots: their pages, their panel in the sidebar and what a conversation shows of its bot (`bots-*.ts*`).

mod bot;
mod calendar;
mod computer;
mod faces;
mod figure;
mod figures;
pub use figures::{Drawing, MIDDLE};
mod form;
mod import;
mod inbox;
mod model;
mod motion;
mod page;
pub mod panel;
mod parts;
pub mod prefs;
mod room;
mod session;
mod state;
mod templates;
#[cfg(test)]
mod tests;
mod tilt;

use ade_core::bots::{Access, Bot, Job, Kind, Memory};
use gpui_kit::{App, SharedString};

use super::nav::BotPlace;

pub use faces::aimed;
pub use page::BotsPage;
pub use panel::{Listed, by_name, carried, figure, in_projects, landing_project, lands_in_project, miniatures, news, panel, row, view};
pub use session::{answers, bots_to_ask, give, on_item, session_bot};

/// What the title bar calls a place, and a screen reader the modal it is in.
pub fn place_name(place: &BotPlace, cx: &mut App) -> SharedString {
    let view = state::shown(cx);
    let bot = |id: &str| view.as_ref().and_then(|view| view.bots.iter().find(|bot| bot.id == id)).map(|bot| bot.name.clone());
    let room = |id: &str| view.as_ref().and_then(|view| view.rooms.iter().find(|room| room.id == id)).map(|room| room.name.clone());
    match place {
        BotPlace::Inbox => "Inbox".into(),
        BotPlace::Work => "Active work".into(),
        BotPlace::Calendar => "Calendar".into(),
        BotPlace::Bot(id, _) => bot(id).unwrap_or_else(|| "Bot".into()).into(),
        BotPlace::Edit(None, _) => "New bot".into(),
        BotPlace::Edit(Some(id), _) => bot(id).map_or("Edit bot".into(), |name| format!("Edit {name}")).into(),
        BotPlace::Room(id) if id.is_empty() => "New group conversation".into(),
        BotPlace::Room(id) => room(id).unwrap_or_else(|| "Group conversation".into()).into(),
        BotPlace::Import(_) => "Import from Grok Bot".into(),
    }
}

/// A bot before its form is filled in.
pub fn new_bot() -> Bot {
    Bot { access: Access::Operate, ..Bot::default() }
}

fn new_memory(bot: &str, kind: Kind) -> Memory {
    Memory { bot: bot.into(), kind, ..Memory::default() }
}

/// What `bot` is asked to do.
fn new_job(bot: &str, prompt: &str) -> Job {
    Job { bot: bot.into(), prompt: prompt.into(), ..Job::default() }
}
