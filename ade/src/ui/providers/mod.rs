//! The agents and their models, accounts and limits (`provider*.ts*`, `agent-*.tsx`, `device-accounts.tsx`, `session-accounts.tsx`).

use ade_host::providers::TerminalCommand;
use gpui_kit::{App, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    Login,
    Logout,
    UsageFleet,
}

/// Signs the device in or out of a provider for a session's agent (`DeviceAccountDialog`).
pub fn account(_what: Account, _session: String, _: &mut Window, _: &mut App) {}

/// An agent's own sign-in or sign-out in a terminal (`ProviderAuthTerminal`); `closed` is called once the dialog is.
pub fn auth_terminal(_command: TerminalCommand, _closed: impl Fn(&mut Window, &mut App) + 'static, _: &mut Window, _: &mut App) {}

/// The providers page in a dialog over the welcome page (`ProvidersPage`); `closed` is called once it is closed.
pub fn show_page(_closed: impl Fn(&mut Window, &mut App) + 'static, _: &mut Window, _: &mut App) {}

/// Asks for the name and command of an agent of the user's own (`AddProvider`), and adds it to the providers.
pub fn add_custom(_: &mut Window, _: &mut App) {}
/// Whether the last check of the agents' own programs found a newer release that is not installed. Asks nothing.
pub fn update_known(_: &App) -> bool {
    false
}
