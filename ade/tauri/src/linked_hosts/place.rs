//! Where a new session starts when this computer balances its load across its linked computers (HOST-15): the
//! weights of the environments page, `Prefer`, `Normal`, `Less often` and `Manual only`, and the same rule for a
//! computer that is often offline. The rule is `environments/place.rs`'s, over this computer and its links.

use std::collections::BTreeMap;

use serde::Serialize;

use super::model::{LESS, MANUAL, NORMAL, PREFER};

/// A computer online less than this share of a day is a laptop, not a host.
const MOSTLY_ONLINE: f64 = 22.0 / 24.0;
/// Days of samples before a computer is judged.
const DAYS_TO_JUDGE: usize = 2;
/// This computer, among the candidates.
pub const HERE: &str = "local";

/// The four weights a stored number stands for.
pub fn weight(stored: u8) -> u8 {
    match stored {
        NORMAL => NORMAL,
        MANUAL => MANUAL,
        weight if weight < NORMAL => LESS,
        _ => PREFER,
    }
}

/// On most of the days it was looked for, the computer was found less than 22 hours of 24.
pub fn often_offline(presence: &BTreeMap<String, (u32, u32)>) -> bool {
    let days: Vec<f64> = presence.values().filter(|(checks, _)| *checks > 0).map(|(checks, online)| f64::from(*online) / f64::from(*checks)).collect();
    days.len() >= DAYS_TO_JUDGE && days.iter().filter(|share| **share < MOSTLY_ONLINE).count() * 2 > days.len()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// `local`, or a link's id.
    pub id: String,
    pub name: String,
    pub weight: u8,
    /// Sessions with a turn running there now.
    pub busy: u32,
    /// It answered, or it is this computer.
    pub reachable: bool,
    /// The link may start sessions there.
    pub operates: bool,
    pub often_offline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Considered {
    pub id: String,
    pub name: String,
    pub busy: u32,
    pub weight: u8,
    /// Why it was left out, empty when it was a candidate.
    pub skipped: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Placement {
    /// `local`, or the link the session starts through.
    pub id: String,
    pub reason: String,
    pub considered: Vec<Considered>,
}

/// The candidate with the least load for its weight, this computer on a tie.
pub fn choose(candidates: &[Candidate]) -> Placement {
    let skipped = |candidate: &Candidate| {
        if candidate.weight == MANUAL {
            "manual only"
        } else if !candidate.reachable {
            "did not answer"
        } else if !candidate.operates {
            "its link is read only"
        } else {
            ""
        }
    };
    let mut considered: Vec<Considered> = candidates
        .iter()
        .map(|candidate| Considered { id: candidate.id.clone(), name: candidate.name.clone(), busy: candidate.busy, weight: candidate.weight, skipped: skipped(candidate).to_string() })
        .collect();
    let mut eligible: Vec<&Candidate> = candidates.iter().filter(|candidate| skipped(candidate).is_empty()).collect();
    // An often offline computer takes a session only when no other can.
    if eligible.iter().any(|candidate| !candidate.often_offline) {
        for candidate in eligible.iter().filter(|candidate| candidate.often_offline) {
            if let Some(entry) = considered.iter_mut().find(|entry| entry.id == candidate.id) {
                entry.skipped = "often offline".into();
            }
        }
        eligible.retain(|candidate| !candidate.often_offline);
    }
    let load = |candidate: &Candidate| (u64::from(candidate.busy) + 1, u64::from(candidate.weight));
    let best = eligible.into_iter().min_by(|a, b| {
        let ((an, ad), (bn, bd)) = (load(a), load(b));
        (an * bd).cmp(&(bn * ad)).then_with(|| (a.id != HERE).cmp(&(b.id != HERE))).then_with(|| a.name.cmp(&b.name))
    });
    match best {
        Some(best) => Placement { id: best.id.clone(), reason: format!("{} has the least load for its weight: {} working.", best.name, best.busy), considered },
        None => Placement { id: HERE.into(), reason: "No linked computer can take the session, so it starts here.".into(), considered },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: &str, weight: u8, busy: u32) -> Candidate {
        Candidate { id: id.into(), name: id.into(), weight, busy, reachable: true, operates: true, often_offline: false }
    }

    #[test]
    fn stored_numbers_fold_to_the_four_weights() {
        assert_eq!([50, 0, 1, 49, 51, 100, 255].map(weight), [50, 0, 25, 25, 100, 100, 100]);
        assert_eq!([PREFER, NORMAL, LESS, MANUAL].map(weight), [PREFER, NORMAL, LESS, MANUAL]);
    }

    #[test]
    fn the_least_loaded_for_its_weight_wins_and_this_computer_wins_a_tie() {
        let pick = |candidates: &[Candidate]| choose(candidates).id;
        assert_eq!(pick(&[candidate(HERE, NORMAL, 0), candidate("studio", NORMAL, 0)]), HERE);
        assert_eq!(pick(&[candidate(HERE, NORMAL, 1), candidate("studio", NORMAL, 0)]), "studio");
        assert_eq!(pick(&[candidate(HERE, NORMAL, 1), candidate("studio", PREFER, 2)]), "studio");
        assert_eq!(pick(&[candidate(HERE, NORMAL, 1), candidate("studio", PREFER, 3)]), HERE);
        assert_eq!(pick(&[candidate(HERE, LESS, 0), candidate("studio", NORMAL, 1)]), HERE);
    }

    #[test]
    fn manual_unreachable_and_read_only_computers_are_left_out_with_a_reason() {
        let placement = choose(&[
            candidate(HERE, NORMAL, 5),
            Candidate { weight: MANUAL, ..candidate("manual", NORMAL, 0) },
            Candidate { reachable: false, ..candidate("down", PREFER, 0) },
            Candidate { operates: false, ..candidate("reader", PREFER, 0) },
        ]);
        assert_eq!(placement.id, HERE);
        assert_eq!(placement.considered.iter().map(|entry| entry.skipped.as_str()).collect::<Vec<_>>(), ["", "manual only", "did not answer", "its link is read only"]);
    }

    #[test]
    fn an_often_offline_computer_takes_a_session_only_when_no_other_can() {
        let laptop = Candidate { often_offline: true, ..candidate("laptop", PREFER, 0) };
        let placement = choose(&[candidate(HERE, NORMAL, 9), laptop.clone()]);
        assert_eq!(placement.id, HERE);
        assert_eq!(placement.considered[1].skipped, "often offline");
        let alone = Candidate { weight: MANUAL, ..candidate(HERE, NORMAL, 0) };
        assert_eq!(choose(&[alone, laptop]).id, "laptop", "nothing else can take it");
        assert_eq!(choose(&[Candidate { weight: MANUAL, ..candidate(HERE, NORMAL, 0) }]).id, HERE);
    }

    #[test]
    fn a_computer_is_often_offline_when_most_days_it_was_found_less_than_22_hours() {
        let days = |shares: &[(u32, u32)]| shares.iter().enumerate().map(|(at, share)| (format!("2027-01-{:02}", at + 1), *share)).collect::<BTreeMap<_, _>>();
        assert!(!often_offline(&days(&[(24, 10)])), "one day judges nothing");
        assert!(often_offline(&days(&[(24, 10), (24, 20)])));
        assert!(!often_offline(&days(&[(24, 24), (24, 22), (24, 10)])));
        assert!(often_offline(&days(&[(24, 21), (24, 22), (24, 10)])));
        assert!(!often_offline(&days(&[(0, 0), (24, 10)])), "a day without checks says nothing");
    }
}
