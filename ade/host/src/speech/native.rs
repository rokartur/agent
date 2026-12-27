//! Use the on-device recognizer on macOS and report its absence on other platforms.

#[cfg(target_os = "macos")]
#[path = "apple.rs"]
mod engine;

#[cfg(not(target_os = "macos"))]
mod engine {
    use std::sync::mpsc::Receiver;

    use crate::speech::{Control, Events, Failure};

    const MISSING: &str = "This build of Agent has no on-device speech engine.";

    /// Why the engine cannot run now; None when it can.
    pub(in crate::speech) fn unavailable() -> Option<String> {
        Some(MISSING.into())
    }

    pub(in crate::speech) fn start(_events: Events, _control: Receiver<Control>) -> Result<(), Failure> {
        Err(Failure::new("unavailable", MISSING))
    }
}

pub(super) use engine::{start, unavailable};
