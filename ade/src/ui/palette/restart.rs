//! "Restart agent session" (`session-restart.ts`): only the composer can show the agent's own question about `/reload`,
//! so the palette asks the one that is mounted.

use std::collections::HashMap;
use std::rc::{Rc, Weak};

use gpui_kit::{App, Global, Window};

type Review = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Default)]
struct Restarts(HashMap<String, Weak<dyn Fn(&mut Window, &mut App)>>);

impl Global for Restarts {}

/// A composer that can restart its session's agent, for as long as it keeps this.
pub struct Offer(#[allow(dead_code)] Review);

pub fn offer_restart(session: &str, review: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) -> Offer {
    let review: Review = Rc::new(review);
    cx.default_global::<Restarts>().0.insert(session.into(), Rc::downgrade(&review));
    Offer(review)
}

pub fn restart_for(session: Option<&str>, cx: &App) -> Option<Review> {
    cx.try_global::<Restarts>()?.0.get(session?)?.upgrade()
}
