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

pub use faces::aimed;
pub use page::BotsPage;
pub use panel::{Listed, by_name, carried, figure, in_projects, landing_project, lands_in_project, miniatures, news, panel, row, view};
pub use session::{answers, bots_to_ask, give, on_item, session_bot};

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
