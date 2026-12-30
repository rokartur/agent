//! Back and forward through the conversations and subagents this session has shown.

use super::*;

const LIMIT: usize = 100;

struct Place {
    session: String,
    run: Option<Arc<Run>>,
}

impl Place {
    fn same(&self, other: &Place) -> bool {
        self.session == other.session && self.run.as_ref().map(|run| &run.id) == other.run.as_ref().map(|run| &run.id)
    }
}

#[derive(Default)]
pub(super) struct Nav {
    places: Vec<Place>,
    at: usize,
    /// The place a step left, while the session at `at` opens.
    from: Option<usize>,
}

impl App {
    fn place(&self) -> Place {
        Place { session: self.session_id.clone(), run: self.viewed.as_ref().map(|view| view.run.clone()) }
    }

    /// Adds what the terminal shows to the history when it is not where the last step went.
    pub(super) fn record_place(&mut self) {
        if self.nav.from.is_some() && self.working.is_some() {
            return;
        }
        let here = self.place();
        let nav = &mut self.nav;
        let from = nav.from.take();
        if let Some(target) = nav.places.get(nav.at) {
            if target.same(&here) {
                return;
            }
            if from.is_some() && target.session == here.session {
                let run = target.run.clone();
                return self.view_run(run);
            }
        }
        if let Some(from) = from.filter(|from| nav.places[*from].session == here.session) {
            // The session did not open: it was deleted, or its file is damaged.
            let gone = nav.places[nav.at].session.clone();
            nav.at = from - nav.places[..from].iter().filter(|place| place.session == gone).count();
            nav.places.retain(|place| place.session != gone);
            return;
        }
        nav.places.truncate(nav.at + 1);
        nav.places.push(here);
        if nav.places.len() > LIMIT {
            nav.places.remove(0);
        }
        nav.at = nav.places.len() - 1;
    }

    pub(super) fn step_place(&mut self, back: bool) {
        self.record_place();
        let here = self.place();
        let nav = &self.nav;
        let next = if back { (0..nav.at).rev().find(|n| !nav.places[*n].same(&here)) } else { (nav.at + 1..nav.places.len()).find(|n| !nav.places[*n].same(&here)) };
        let Some(next) = next else {
            self.hint = Some((format!("Nothing to go {} to", if back { "back" } else { "forward" }), Instant::now()));
            return;
        };
        let (session, run) = (nav.places[next].session.clone(), nav.places[next].run.clone());
        if session == here.session {
            self.nav.at = next;
            return self.view_run(run);
        }
        let refusal = if self.working.is_some() || self.pending_control.is_some() {
            Some("Another conversation opens after the turn ends")
        } else if self.session_path.is_none() {
            Some("Leaving a private conversation would lose it")
        } else {
            None
        };
        if let Some(refusal) = refusal {
            self.hint = Some((refusal.into(), Instant::now()));
            return;
        }
        self.start(Command::Resume(session));
        if self.working.is_some() {
            self.nav.from = Some(std::mem::replace(&mut self.nav.at, next));
        }
    }

    /// The conversation went on under a new id, so the history does not lead to its old copy.
    pub(super) fn rename_place(&mut self, id: &str) {
        if let Some(place) = self.nav.places.get_mut(self.nav.at) {
            place.session = id.to_string();
        }
    }
}
