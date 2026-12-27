//! The first run and the choice of a project for a new session (`onboarding-*.ts*`).

use gpui_kit::{App, Window};

use super::unbuilt::unbuilt;

unbuilt!(
    /// The welcome in place of the workspace, until the user has gone through it.
    Welcome()
);

/// Whether the main window starts with the welcome.
pub fn wanted(_: &App) -> bool {
    false
}

/// Asks for the project of a new session (`NewSessionProjectMenu`).
pub fn choose_project(_: &mut Window, _: &mut App) {}
