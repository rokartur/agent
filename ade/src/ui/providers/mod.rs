//! The agents and their models, accounts and limits (`provider*.ts*`, `agent-*.tsx`, `device-accounts.tsx`, `session-accounts.tsx`).

use gpui_kit::{App, Window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    Login,
    Logout,
    UsageFleet,
}

/// Signs the device in or out of a provider for a session's agent (`DeviceAccountDialog`).
pub fn account(_what: Account, _session: String, _: &mut Window, _: &mut App) {}

/// Whether the last check of the agents' own programs found a newer release that is not installed. Asks nothing.
pub fn update_known(_: &App) -> bool {
    false
}
