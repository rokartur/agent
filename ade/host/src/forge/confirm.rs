//! Confirmation the window cannot skip: an action that merges, closes, deletes, publishes or writes on the default
//! branch does nothing without the token of its own ask. The token is bound to this process, the folder, the action
//! and the state it was asked in, so a yes to one state is not a yes to another.

use std::sync::OnceLock;

use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeConfirm {
    pub token: String,
    /// The question, as the button asks it: "Merge #7?".
    pub title: String,
    /// What it does and what it leaves.
    pub detail: String,
}

/// What an action did. With `confirm` set it did nothing yet: the same call with `confirm.token` does it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeOutcome {
    pub done: bool,
    pub confirm: Option<ForgeConfirm>,
    /// What happened, what was kept and what to do next.
    pub message: String,
    /// The page of what was made: a pull request, an issue, a repository.
    pub url: String,
    /// A review the host took in part, with `done` unset: how many of its parts are there, its line comments in order
    /// and then its text.
    pub posted: u32,
}

impl ForgeOutcome {
    pub fn done(message: impl Into<String>) -> ForgeOutcome {
        ForgeOutcome { done: true, message: message.into(), ..ForgeOutcome::default() }
    }

    pub fn made(message: impl Into<String>, url: impl Into<String>) -> ForgeOutcome {
        ForgeOutcome { done: true, message: message.into(), url: url.into(), ..ForgeOutcome::default() }
    }
}

fn secret() -> &'static [u8; 32] {
    static SECRET: OnceLock<[u8; 32]> = OnceLock::new();
    SECRET.get_or_init(|| {
        let mut bytes = [0u8; 32];
        // Without the system's random numbers no token is ever right, so nothing is confirmed.
        if SystemRandom::new().fill(&mut bytes).is_err() {
            bytes = [0u8; 32];
        }
        bytes
    })
}

pub fn token(parts: &[&str]) -> String {
    let mut bytes = secret().to_vec();
    for part in parts {
        bytes.extend_from_slice(&(part.len() as u64).to_le_bytes());
        bytes.extend_from_slice(part.as_bytes());
    }
    digest(&SHA256, &bytes).as_ref()[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `None` when `given` is the token of `parts`; otherwise the outcome that asks.
pub fn ask(given: Option<&str>, parts: &[&str], title: impl Into<String>, detail: impl Into<String>) -> Option<ForgeOutcome> {
    let token = token(parts);
    if secret() != &[0u8; 32] && given == Some(token.as_str()) {
        return None;
    }
    Some(ForgeOutcome { confirm: Some(ForgeConfirm { token, title: title.into(), detail: detail.into() }), ..ForgeOutcome::default() })
}
