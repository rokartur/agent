//! What the page is told about background activity: one value for the settings page and the sidebar's footer, sent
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

#[cfg(test)]
mod tests {
    use super::super::power;
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/background-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn background_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(specta::Types::default().register::<BackgroundState>().register::<power::Schedule>());
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/background`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/background-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
        );
    }
}
