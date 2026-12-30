//! What the window is told about background activity: one value for the settings page and the sidebar's footer, sent
//! whole after every change. Building it runs no system tool; the lock and the battery are `power::Schedule`'s, which
//! is asked for apart.

use serde::Serialize;

use super::{activity, resume, stay};

/// The keep awake switch and what it does now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Awake {
    /// `keep_awake`: hold the computer awake while a turn runs.
    pub enabled: bool,
    /// The hold is taken now: `caffeinate -i` on macOS, which ends with the last turn, the switch or the window.
    pub held: bool,
    /// The turns that run in this window.
    pub running: u32,
    /// `policy.json` sets `keep_awake`, so it cannot be changed here.
    pub locked: bool,
}

/// The resume switch and what this start of the window did with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Resume {
    /// `resume_on_start`, off unless the user turns it on.
    pub enabled: bool,
    /// `policy.json` sets `resume_on_start`, so it cannot be changed here.
    pub locked: bool,
    /// The recoveries in a row that may be cut off before a session waits for its user.
    pub limit: u32,
    pub report: resume::Report,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct BackgroundState {
    pub activity: activity::View,
    pub awake: Awake,
    pub resume: Resume,
    pub stay: stay::Stay,
}
