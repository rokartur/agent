//! Agent's addition: a clock that stands still until it is told to go on, for pictures of a movement at a given time.
//! Debug builds only.

use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use futures::channel::oneshot;
use gpui_scheduler::Instant;

struct Held {
    now: Instant,
    timers: Vec<(Instant, oneshot::Sender<()>)>,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

/// Stops the time of every executor at `now`, or lets it run again, which ends the timers that began meanwhile.
pub fn hold_clock(now: Option<Instant>) {
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = now.map(|now| Held {
        now,
        timers: Vec::new(),
    });
}

/// Moves the held clock on, from one timer's end to the next, and answers whether it stands `by` further.
///
/// It stops where a timer ends, so that what waits for the timer runs at its time.
pub fn advance_clock(by: Duration) -> Option<Duration> {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let held = held.as_mut()?;
    let until = held.now + by;
    let next = held.timers.iter().map(|(end, _)| *end).min();
    held.now = next.map_or(until, |next| next.clamp(held.now, until));
    let now = held.now;
    for (_, timer) in held.timers.extract_if(.., |(end, _)| *end <= now) {
        let _ = timer.send(());
    }
    Some(until - now)
}

/// Whether the clock is held, and with it the frames a window draws by itself.
pub(crate) fn holds() -> bool {
    now().is_some()
}

pub(crate) fn now() -> Option<Instant> {
    Some(
        HELD.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()?
            .now,
    )
}

/// The end of a timer that begins now, while the clock is held.
pub(crate) fn timer(lasts: Duration) -> Option<oneshot::Receiver<()>> {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let held = held.as_mut()?;
    let (sender, receiver) = oneshot::channel();
    if lasts.is_zero() {
        let _ = sender.send(());
    } else {
        held.timers.push((held.now + lasts, sender));
    }
    Some(receiver)
}
