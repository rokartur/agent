//! The background work the agent of a thread said it waits on. While any of it runs the thread counts as working, also
//! between turns. Work the agent did not name, such as a dev server, holds nothing.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// Ended work remembered, so a late wait on it is told apart from an id the agent made up.
const REMEMBERED: usize = 256;
/// How long the thread still counts as working after its last awaited work ended: the agent's next turn may start.
pub const SETTLES_IN: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Work,
    /// Only the user can end the work, as with a sign-in.
    User,
}

#[derive(Debug, PartialEq)]
pub struct Marked {
    pub matched: Vec<String>,
    pub unmatched: Vec<String>,
}

#[derive(Default)]
pub struct Waits {
    running: HashSet<String>,
    ended: VecDeque<String>,
    /// Each awaited id and whether it needs the user.
    marks: HashMap<String, bool>,
    settling: Option<Instant>,
}

impl Waits {
    /// Takes the ids of all the work that runs now. Whether the last awaited work just ended.
    pub fn update(&mut self, running: impl IntoIterator<Item = String>, now: Instant) -> bool {
        let running: HashSet<String> = running.into_iter().collect();
        self.ended.extend(self.running.difference(&running).cloned());
        self.ended.drain(..self.ended.len().saturating_sub(REMEMBERED));
        self.running = running;
        let waited = !self.marks.is_empty();
        self.marks.retain(|id, _| self.running.contains(id));
        self.settle(waited, now)
    }

    /// Whether `id` was listed, running or ended.
    pub fn knows(&self, id: &str) -> bool {
        self.running.contains(id) || self.ended.iter().any(|ended| ended == id)
    }

    /// Waits on `ids`, or no longer does without `waiting`.
    pub fn mark(&mut self, ids: &[String], waiting: bool, needs_user: bool, now: Instant) -> Marked {
        let (matched, unmatched): (Vec<String>, Vec<String>) = ids.iter().cloned().partition(|id| self.running.contains(id));
        let waited = !self.marks.is_empty();
        for id in &matched {
            if waiting {
                self.marks.insert(id.clone(), needs_user);
            } else {
                self.marks.remove(id);
            }
        }
        self.settle(waited, now);
        Marked { matched, unmatched }
    }

    pub fn waited(&self) -> bool {
        !self.marks.is_empty()
    }

    /// The user stopped the turn, or it failed: nothing is waited on.
    pub fn clear(&mut self) {
        self.marks.clear();
        self.settling = None;
    }

    pub fn hold(&self, now: Instant) -> Option<Hold> {
        if self.marks.values().any(|needs_user| *needs_user) {
            return Some(Hold::User);
        }
        (!self.marks.is_empty() || self.settling.is_some_and(|until| now < until)).then_some(Hold::Work)
    }

    fn settle(&mut self, waited: bool, now: Instant) -> bool {
        let over = waited && self.marks.is_empty();
        if over {
            self.settling = Some(now + SETTLES_IN);
        } else if !self.marks.is_empty() {
            self.settling = None;
        }
        over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn only_marked_work_holds_and_only_until_it_ends() {
        let (mut waits, now) = (Waits::default(), Instant::now());
        waits.update(ids(&["server", "build"]), now);
        assert_eq!(waits.hold(now), None, "a dev server nobody waits on");
        assert_eq!(waits.mark(&ids(&["build", "typo"]), true, false, now), Marked { matched: ids(&["build"]), unmatched: ids(&["typo"]) });
        assert_eq!(waits.hold(now), Some(Hold::Work));
        assert!(!waits.update(ids(&["server", "build", "other"]), now), "it still runs");
        assert!(waits.update(ids(&["server"]), now), "it ended");
        assert_eq!(waits.hold(now), Some(Hold::Work), "the agent's next turn may start");
        assert_eq!(waits.hold(now + SETTLES_IN), None);
        assert!(waits.knows("build") && !waits.knows("typo"));
        assert_eq!(waits.mark(&ids(&["build"]), true, false, now).matched, ids(&[]), "ended work cannot be waited on");
    }

    #[test]
    fn a_wait_can_need_the_user_and_ends_when_cleared_or_stopped() {
        let (mut waits, now) = (Waits::default(), Instant::now());
        waits.update(ids(&["login", "build"]), now);
        waits.mark(&ids(&["login"]), true, true, now);
        waits.mark(&ids(&["build"]), true, false, now);
        assert_eq!(waits.hold(now), Some(Hold::User));
        waits.mark(&ids(&["login"]), false, false, now);
        assert_eq!(waits.hold(now), Some(Hold::Work));
        waits.mark(&ids(&["build"]), false, false, now);
        assert_eq!(waits.hold(now + SETTLES_IN), None);
        waits.mark(&ids(&["build"]), true, false, now);
        waits.clear();
        assert_eq!(waits.hold(now), None, "a stopped turn holds nothing");
    }

    #[test]
    fn ended_work_is_remembered_within_a_limit() {
        let (mut waits, now) = (Waits::default(), Instant::now());
        for n in 0..REMEMBERED + 10 {
            waits.update([n.to_string()], now);
        }
        assert!(waits.ended.len() <= REMEMBERED && !waits.knows("0") && waits.knows("20"));
    }
}
