//! How the interface's own repeating work follows the background activity profile (`background-probe.ts`). There are two
//! kinds of it, and each has its rule:
//!
//! - A read a view repeats to stay current (`every`) keeps its own interval. A pause of the profile holds its timer and
//!   nothing else: the first read, a refresh and the read after the pause ends all happen at once.
//! - Work on the profile's schedule (`on_profile`: automatic pull, provider checks) waits the profile's interval. It
//!   does not run while the profile turns it off or pauses, beside a command the user started, or while a turn runs.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ade_host::background::{Pause, Schedule, background_schedule};
use gpui_kit::{App, AppContext as _, Context, Entity, FutureExt as _, Global, Subscription, Task, WeakEntity};

use crate::host;

/// The schedule in effect, None until the host answers. Every repeat shares it, and nothing is asked while none runs.
pub struct Reader {
    pub schedule: Option<Schedule>,
    _heard: Subscription,
    asking: Task<()>,
}

struct Shared(WeakEntity<Reader>);

impl Global for Shared {}

pub fn reader(cx: &mut App) -> Entity<Reader> {
    if let Some(reader) = cx.try_global::<Shared>().and_then(|shared| shared.0.upgrade()) {
        return reader;
    }
    let reader = cx.new(|cx| {
        let heard = host::on("background-state", cx, |reader: &mut Reader, _: serde_json::Value, cx| reader.ask(cx));
        let mut reader = Reader { schedule: None, _heard: heard, asking: Task::ready(()) };
        reader.ask(cx);
        reader
    });
    cx.set_global(Shared(reader.downgrade()));
    reader
}

impl Reader {
    /// What is not known pauses nothing.
    pub fn paused(&self) -> bool {
        self.schedule.is_some_and(|schedule| schedule.paused != Pause::No)
    }

    fn ask(&mut self, cx: &mut Context<Reader>) {
        self.asking = cx.spawn(async move |this, cx| {
            loop {
                let Ok(asked) = this.update(cx, |_, cx| host::call(background_schedule, cx)) else { return };
                // One that could not be read keeps the last, and is asked for again in a minute.
                let again = match asked.await {
                    Ok(schedule) => {
                        let changed = this.update(cx, |reader, cx| {
                            if reader.schedule != Some(schedule) {
                                reader.schedule = Some(schedule);
                                cx.notify();
                            }
                        });
                        if changed.is_err() {
                            return;
                        }
                        schedule.power_check_seconds
                    }
                    Err(_) => 60,
                };
                if again == 0 {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(u64::from(again))).await;
            }
        });
    }
}

/// Repeats as long as it is kept.
pub struct Repeat {
    _reader: Entity<Reader>,
    _resumes: Option<Subscription>,
    _task: Task<()>,
}

/// Calls `run` every `interval`, first one interval from now. When a pause of the profile ends it is called at once.
pub fn every<V: 'static>(interval: Duration, cx: &mut Context<V>, run: impl Fn(&mut V, &mut Context<V>) + 'static) -> Repeat {
    let (reader, run) = (reader(cx), Rc::new(run));
    let was = Cell::new(reader.read(cx).paused());
    let again = run.clone();
    let resumes = cx.observe(&reader, move |view, reader, cx| {
        let paused = reader.read(cx).paused();
        if was.replace(paused) && !paused {
            again(view, cx);
        }
    });
    let asked = reader.downgrade();
    let task = cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(interval).await;
            let ran = this.update(cx, |view, cx| {
                if !asked.upgrade().is_some_and(|reader| reader.read(cx).paused()) {
                    run(view, cx);
                }
            });
            if ran.is_err() {
                return;
            }
        }
    });
    Repeat { _reader: reader, _resumes: Some(resumes), _task: task }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    GitFetch,
    HealthCheck,
}

/// How long work that follows the profile waits between runs, None while it should not run or nothing is known yet.
pub fn wait(schedule: Option<Schedule>, probe: Probe) -> Option<Duration> {
    let schedule = schedule?;
    let seconds = if probe == Probe::GitFetch { schedule.git_fetch_seconds } else { schedule.health_check_seconds };
    (seconds > 0).then(|| Duration::from_secs(u64::from(seconds)))
}

/// The wait before the run after `failures` failed ones in a row: from half a minute, doubled each time up to a quarter
/// of an hour, and never under the interval.
pub fn failure_delay(failures: u32, interval: Duration) -> Duration {
    if failures == 0 {
        return interval;
    }
    interval.max(Duration::from_secs((30 << (failures - 1).min(5)).min(900)))
}

/// Repeats `task`, which answers whether it worked, on the profile's interval. It starts only while `free` says that
/// nothing the user started runs there and no turn runs; one that may not start is skipped, not made up for. The next
/// wait begins when a run ends, so two never overlap.
pub fn on_profile<V: 'static>(probe: Probe, minimum: Duration, cx: &mut Context<V>, free: impl Fn(&V, &App) -> bool + 'static, task: impl Fn(&mut V, &mut Context<V>) -> Task<bool> + 'static) -> Repeat {
    let reader = reader(cx);
    let every = move |reader: &Entity<Reader>, cx: &App| wait(reader.read(cx).schedule, probe);
    let was = Cell::new(every(&reader, cx));
    let (tell, changed) = async_channel::bounded(1);
    let changes = cx.observe(&reader, move |_, reader, cx| {
        let now = every(&reader, cx);
        if was.replace(now) != now {
            // One that waits there already says the same.
            let _ = tell.try_send(());
        }
    });
    let asked = reader.downgrade();
    let task = cx.spawn(async move |this, cx| {
        let mut failures = 0;
        loop {
            let interval = this.read_with(cx, |_, cx| asked.upgrade().and_then(|reader| every(&reader, cx)));
            let Ok(interval) = interval else { return };
            // Another interval starts its own wait, and none runs once the profile turned the work off.
            let due = match interval {
                Some(interval) => {
                    let delay = failure_delay(failures, interval.max(minimum));
                    changed.recv().with_timeout(delay, cx.background_executor()).await.is_err()
                }
                None => changed.recv().await.is_err(),
            };
            if !due {
                failures = 0;
                continue;
            }
            let turn = this.update(cx, |view, cx| free(view, cx).then(|| host::blocking(|app| ade_host::window::working(app.state()), cx)));
            let Ok(turn) = turn else { return };
            let Some(turn) = turn else { continue };
            if turn.await {
                continue;
            }
            // The answer took a moment: the user may have started a command meanwhile.
            let Ok(run) = this.update(cx, |view, cx| free(view, cx).then(|| task(view, cx))) else { return };
            if let Some(run) = run {
                failures = if run.await { 0 } else { failures + 1 };
            }
        }
    });
    Repeat { _reader: reader, _resumes: Some(changes), _task: task }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule(fetch: u32, health: u32, paused: Pause) -> Schedule {
        Schedule { git_fetch_seconds: fetch, health_check_seconds: health, power_check_seconds: 30, power: Default::default(), paused }
    }

    #[test]
    fn work_on_the_profile_waits_its_interval_and_not_at_all_while_it_is_off_or_unknown() {
        assert_eq!(wait(Some(schedule(30, 300, Pause::No)), Probe::GitFetch), Some(Duration::from_secs(30)));
        assert_eq!(wait(Some(schedule(0, 900, Pause::No)), Probe::HealthCheck), Some(Duration::from_secs(900)));
        assert_eq!(wait(Some(schedule(0, 900, Pause::No)), Probe::GitFetch), None);
        assert_eq!(wait(None, Probe::GitFetch), None);
    }

    #[test]
    fn a_run_that_fails_waits_longer_each_time_and_never_under_the_interval() {
        let delay = |failures, seconds| failure_delay(failures, Duration::from_secs(seconds)).as_secs();
        assert_eq!([delay(0, 30), delay(1, 30), delay(2, 30), delay(5, 30), delay(6, 30), delay(60, 30)], [30, 30, 60, 480, 900, 900]);
        assert_eq!(delay(1, 3600), 3600);
    }
}
