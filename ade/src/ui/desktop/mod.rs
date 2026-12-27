//! The app among other apps: links that open it, what it copies and pastes, window pictures, updates
//! (`desktop-*.ts*`, `window-snapshot*.tsx`, `snapshot-*.ts`, `update-*.ts*`, system notifications).

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Empty, Window};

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

/// Updates the app, the agents' programs and the other computers in one go (`UpdateEverything`).
pub fn update_everything(_: &mut Window, _: &mut App) {}
