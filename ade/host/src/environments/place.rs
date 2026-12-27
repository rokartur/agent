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

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(name: &str, weight: u8, busy: u32) -> Candidate {
        Candidate { name: name.into(), weight, busy, reachable: true, has_project: true, often_offline: false }
    }

    #[test]
    fn stored_numbers_fold_to_the_four_weights() {
        assert_eq!([None, Some(50), Some(0), Some(1), Some(49), Some(51), Some(100), Some(255)].map(weight), [50, 50, 0, 25, 25, 100, 100, 100]);
    }

    #[test]
    fn the_least_loaded_for_its_weight_wins_and_this_computer_wins_a_tie() {
        let pick = |candidates: &[Candidate]| choose(candidates).0;
        assert_eq!(pick(&[candidate("local", NORMAL, 0), candidate("studio", NORMAL, 0)]), "local");
        assert_eq!(pick(&[candidate("local", NORMAL, 1), candidate("studio", NORMAL, 0)]), "studio");
        // Two working on a preferred computer weigh as one on a normal one.
        assert_eq!(pick(&[candidate("local", NORMAL, 1), candidate("studio", PREFER, 2)]), "studio");
        assert_eq!(pick(&[candidate("local", NORMAL, 1), candidate("studio", PREFER, 3)]), "local");
        assert_eq!(pick(&[candidate("local", LESS, 0), candidate("studio", NORMAL, 0)]), "studio");
        assert_eq!(pick(&[candidate("local", LESS, 0), candidate("studio", NORMAL, 1)]), "local");
        assert_eq!(pick(&[candidate("local", NORMAL, 3), candidate("b", NORMAL, 1), candidate("a", NORMAL, 1)]), "a");
    }

    #[test]
    fn manual_unreachable_and_projectless_computers_are_left_out_with_the_reason() {
        let mut down = candidate("down", PREFER, 0);
        down.reachable = false;
        let mut empty = candidate("empty", PREFER, 0);
        empty.has_project = false;
        let (name, _, considered) = choose(&[candidate("local", NORMAL, 9), candidate("manual", MANUAL, 0), down, empty]);
        assert_eq!(name, "local");
        assert_eq!(considered.iter().map(|entry| entry.skipped.as_str()).collect::<Vec<_>>(), ["", "manual only", "did not answer", "has no session in this folder yet"]);
        let (name, reason, _) = choose(&[candidate("local", MANUAL, 0)]);
        assert_eq!((name.as_str(), reason.as_str()), ("local", "No computer can take the session, so it starts here."));
    }

    #[test]
    fn an_often_offline_computer_is_picked_only_when_no_other_can_take_the_session() {
        let presence = |days: &[(u32, u32)]| days.iter().enumerate().map(|(at, sample)| (format!("2026-12-{:02}", at + 1), *sample)).collect::<BTreeMap<_, _>>();
        assert!(!often_offline(&presence(&[(10, 2)])));
        assert!(often_offline(&presence(&[(10, 2), (10, 9), (4, 1)])));
        assert!(!often_offline(&presence(&[(10, 10), (12, 11), (4, 1)])));
        assert!(!often_offline(&presence(&[(0, 0), (10, 1)])));
        let mut laptop = candidate("laptop", PREFER, 0);
        laptop.often_offline = true;
        let (name, _, considered) = choose(&[candidate("studio", NORMAL, 5), laptop.clone()]);
        assert_eq!((name.as_str(), considered[1].skipped.as_str()), ("studio", "often offline"));
        let mut manual = candidate("studio", MANUAL, 0);
        manual.reachable = true;
        assert_eq!(choose(&[manual, laptop]).0, "laptop");
    }
}
