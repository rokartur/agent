//! Where a new session starts when this device balances its load: each computer has a weight the user set, and the
//! busiest gets the fewest. A device setting, like T3 Code's: another device of the same user may weigh the same
//! computers differently.

use std::collections::BTreeMap;

use serde::Serialize;

pub const PREFER: u8 = 100;
pub const NORMAL: u8 = 50;
pub const LESS: u8 = 25;
pub const MANUAL: u8 = 0;
/// A computer online less than this share of a day is a laptop, not a host.
const MOSTLY_ONLINE: f64 = 22.0 / 24.0;
/// Days of samples before a computer is judged.
const DAYS_TO_JUDGE: usize = 2;

/// The four weights a stored number stands for.
pub fn weight(stored: Option<u8>) -> u8 {
    match stored {
        None | Some(NORMAL) => NORMAL,
        Some(MANUAL) => MANUAL,
        Some(weight) if weight < NORMAL => LESS,
        Some(_) => PREFER,
    }
}

/// On most of the days it was looked for, the computer was online less than 22 hours of 24.
pub fn often_offline(presence: &BTreeMap<String, (u32, u32)>) -> bool {
    let days: Vec<f64> = presence.values().filter(|(checks, _)| *checks > 0).map(|(checks, online)| f64::from(*online) / f64::from(*checks)).collect();
    days.len() >= DAYS_TO_JUDGE && days.iter().filter(|share| **share < MOSTLY_ONLINE).count() * 2 > days.len()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// `local` or a host's name.
    pub name: String,
    pub weight: u8,
    /// Sessions with a turn running there now.
    pub busy: u32,
    /// The listener answered, or it is this computer.
    pub reachable: bool,
    /// The project's folder was used there before, or it is this computer.
    pub has_project: bool,
    pub often_offline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Considered {
    pub name: String,
    pub busy: u32,
    pub weight: u8,
    /// Why it was left out, empty when it was a candidate.
    pub skipped: String,
}

/// The candidate with the least load for its weight, this computer on a tie, and what was said of each.
pub fn choose(candidates: &[Candidate]) -> (String, String, Vec<Considered>) {
    let skipped = |candidate: &Candidate| {
        if candidate.weight == MANUAL {
            "manual only"
        } else if !candidate.reachable {
            "did not answer"
        } else if !candidate.has_project {
            "has no session in this folder yet"
        } else {
            ""
        }
    };
    let mut considered: Vec<Considered> =
        candidates.iter().map(|candidate| Considered { name: candidate.name.clone(), busy: candidate.busy, weight: candidate.weight, skipped: skipped(candidate).to_string() }).collect();
    let mut eligible: Vec<&Candidate> = candidates.iter().filter(|candidate| skipped(candidate).is_empty()).collect();
    // An often offline computer takes a session only when no other can.
    if eligible.iter().any(|candidate| !candidate.often_offline) {
        for candidate in eligible.iter().filter(|candidate| candidate.often_offline) {
            if let Some(entry) = considered.iter_mut().find(|entry| entry.name == candidate.name) {
                entry.skipped = "often offline".into();
            }
        }
        eligible.retain(|candidate| !candidate.often_offline);
    }
    // Load per weight, as a fraction compared without rounding: (busy + 1) / weight.
    let load = |candidate: &Candidate| (u64::from(candidate.busy) + 1, u64::from(candidate.weight));
    let best = eligible.into_iter().min_by(|a, b| {
        let ((an, ad), (bn, bd)) = (load(a), load(b));
        (an * bd).cmp(&(bn * ad)).then_with(|| (a.name != super::config::LOCAL).cmp(&(b.name != super::config::LOCAL))).then_with(|| a.name.cmp(&b.name))
    });
    match best {
        Some(best) => (best.name.clone(), format!("{} has the least load for its weight: {} working.", best.name, best.busy), considered),
        None => (super::config::LOCAL.to_string(), "No computer can take the session, so it starts here.".to_string(), considered),
    }
}
