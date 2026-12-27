//! The app among other apps: links that open it, what it copies and pastes, window pictures, updates
//! (`desktop-*.ts*`, `window-snapshot*.tsx`, `snapshot-*.ts`, `update-*.ts*`, system notifications).

mod alt_tap;
mod copy;
pub mod linked;
mod links;
pub mod notifications;
pub mod prompt_link;
pub mod snapshots;
pub mod star;
pub mod updates;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Empty, Window};

use super::keys::Command;

/// Hears links, notifications and the menu for the main window, and draws what they ask. The workspace holds one and
/// draws it over everything else.
pub struct Desktop {}

impl Desktop {
    pub fn new(_: &mut Window, _: &mut Context<Desktop>) -> Desktop {
        Desktop {}
    }

    /// Runs a `desktop::…` command; false for any other.
    pub fn run(&mut self, _command: &Command, _: &mut Window, _: &mut Context<Desktop>) -> bool {
        false
    }
}

impl Render for Desktop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Desktop>) -> impl IntoElement {
        Empty
    }
}
