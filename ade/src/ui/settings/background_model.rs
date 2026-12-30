//! What the background activity says: a profile's name and values in words, the pause, the hold on the computer's wake
//! and what a start resumed (`background-model.ts`), and how repeating work follows the profile (`background-probe.ts`).

use std::time::Duration;

use ade_host::background::{Awake, Pause, Profile, Report, Skip, Values};
use gpui_kit::{App, SharedString};

use crate::i18n::{tr, tr_with};

/// The profiles in the order the page lists them (T3 Code's, with Custom for its Advanced).
pub const PROFILES: [(Profile, &str); 4] = [(Profile::Balanced, "Balanced"), (Profile::Performance, "Performance"), (Profile::BatterySaver, "Battery saver"), (Profile::Custom, "Custom")];

/// One of Custom's intervals, within the bounds the host keeps it in (`clamp` in host/src/background/activity.rs).
pub struct Interval {
    pub id: &'static str,
    pub title: &'static str,
    description: &'static str,
    min: u32,
    max: u32,
    /// 0 turns the work off.
    off: bool,
    pub seconds: fn(&mut Values) -> &mut u32,
}

pub const INTERVALS: [Interval; 3] = [
    Interval {
        id: "background-git-fetch-seconds",
        title: "Git fetch interval",
        description: "Seconds between the fetches of automatic pull while a thread's details are open, {min} to {max}. 0 fetches once, as they open.",
        min: 5,
        max: 86_400,
        off: true,
        seconds: |values| &mut values.git_fetch_seconds,
    },
    Interval {
        id: "background-health-check-seconds",
        title: "Provider health interval",
        description: "Seconds between checks while Providers is open and agents are idle, {min} to {max}. 0 turns them off.",
        min: 30,
        max: 86_400,
        off: true,
        seconds: |values| &mut values.health_check_seconds,
    },
    Interval {
        id: "background-power-check-seconds",
        title: "Power check interval",
        description: "Seconds a reading of the lock, the battery and low power mode is good for, {min} to {max}.",
        min: 5,
        max: 3_600,
        off: false,
        seconds: |values| &mut values.power_check_seconds,
    },
];

type Pauses = fn(&mut Values) -> &mut bool;

pub const PAUSES: [(&str, &str, Pauses); 3] = [
    ("background-pause-when-locked", "Pause when the computer is locked", |values| &mut values.pause_when_locked),
    ("background-pause-on-low-power", "Pause in low power mode", |values| &mut values.pause_on_low_power),
    ("background-pause-on-battery", "Pause on battery", |values| &mut values.pause_on_battery),
];

impl Interval {
    pub fn describe(&self, cx: &App) -> SharedString {
        tr_with(self.description, &[("min", &self.min), ("max", &self.max)], cx)
    }

    /// What the up and down keys stay in.
    pub fn range(&self) -> std::ops::RangeInclusive<f64> {
        (if self.off { 0. } else { self.min.into() })..=self.max.into()
    }

    /// What the page says under a value it will not save.
    pub fn error(&self, cx: &App) -> SharedString {
        let words = if self.off { "Not saved. Enter 0 or a whole number from {min} to {max}." } else { "Not saved. Enter a whole number from {min} to {max}." };
        tr_with(words, &[("min", &self.min), ("max", &self.max)], cx)
    }

    /// A typed interval as seconds the host accepts, or None when it is not a whole number within the bounds.
    pub fn parse(&self, text: &str) -> Option<u32> {
        let typed = text.trim();
        let digits = (1..=6).contains(&typed.len()) && typed.bytes().all(|byte| byte.is_ascii_digit());
        let seconds: u32 = digits.then(|| typed.parse().ok()).flatten()?;
        let good = if seconds == 0 { self.off } else { (self.min..=self.max).contains(&seconds) };
        good.then_some(seconds)
    }
}

/// "every 30 seconds", "every 5 minutes", "every hour"; "off" for 0.
fn every(seconds: u32, cx: &App) -> SharedString {
    let count = |words, count: u32| tr_with(words, &[("count", &count)], cx);
    match seconds {
        0 => tr("off", cx),
        1 => tr("every second", cx),
        60 => tr("every minute", cx),
        3600 => tr("every hour", cx),
        _ if seconds.is_multiple_of(3600) => count("every {count} hours", seconds / 3600),
        _ if seconds.is_multiple_of(60) => count("every {count} minutes", seconds / 60),
        _ => count("every {count} seconds", seconds),
    }
}

/// When a profile holds its background work off.
fn pauses(values: &Values) -> &'static str {
    match (values.pause_when_locked, values.pause_on_low_power, values.pause_on_battery) {
        (true, true, true) => "Pauses while the computer is locked, in low power mode or on battery.",
        (true, true, false) => "Pauses while the computer is locked or in low power mode.",
        (true, false, true) => "Pauses while the computer is locked or on battery.",
        (false, true, true) => "Pauses in low power mode or on battery.",
        (true, false, false) => "Pauses while the computer is locked.",
        (false, true, false) => "Pauses in low power mode.",
        (false, false, true) => "Pauses on battery.",
        (false, false, false) => "Never pauses.",
    }
}

/// A profile's values in words, as the page shows them under its name: what the app does with them, and no more.
/// Provider checks run only on the Providers page.
pub fn summary(values: &Values, cx: &App) -> String {
    let fetch = match values.git_fetch_seconds {
        0 => tr("Automatic pull fetches once and not again.", cx),
        seconds => tr_with("Automatic pull fetches again {every}.", &[("every", &every(seconds, cx))], cx),
    };
    format!("{fetch} {}", tr(pauses(values), cx))
}

/// What the background work does now.
pub fn pause_line(paused: Pause) -> &'static str {
    match paused {
        Pause::Locked => "Paused now: the computer is locked.",
        Pause::LowPower => "Paused now: low power mode is on.",
        Pause::Battery => "Paused now: the computer runs on battery.",
        Pause::No => "Running now.",
    }
}

/// What the keep awake switch does now.
pub fn awake_line(awake: &Awake, cx: &App) -> SharedString {
    match awake {
        Awake { enabled: false, .. } => tr("Off. The computer may sleep while agents work.", cx),
        Awake { held: true, running: 1, .. } => tr("On. The computer stays awake while 1 turn runs.", cx),
        Awake { held: true, running, .. } => tr_with("On. The computer stays awake while {count} turns run.", &[("count", running)], cx),
        Awake { running: 0, .. } => tr("On. No turn runs now, so the computer may sleep.", cx),
        _ => tr("On, but Agent could not keep the computer awake. Its log says why.", cx),
    }
}

/// Why a thread that was working when Agent closed was left as it was.
pub fn skip_label(reason: Skip, limit: u32, cx: &App) -> SharedString {
    let words = match reason {
        Skip::Disabled => "Left as it was: continuing after restarts is off.",
        Skip::Archived => "Left as it was: it is archived.",
        Skip::Finished => "Left as it was: its turn had ended.",
        Skip::Approval => "Left as it was: it waits for your approval.",
        Skip::Question => "Left as it was: it waits for your answer.",
        Skip::Secret => "Left as it was: it waits for a secret from you.",
        Skip::Served => "Left as it was: a session server runs it.",
        Skip::NoAgentSession => "Left as it was: its agent kept no session to go back to.",
        Skip::CrashLoop => return tr_with("Left as it was: {limit} resumes in a row were cut off. Send it a message to go on.", &[("limit", &limit)], cx),
        Skip::Failed => "Not resumed: the message could not be sent. Open the thread and send one.",
    };
    tr(words, cx)
}

/// One line for what this start did with the threads a quit cut off.
pub fn report_line(report: &Report, cx: &App) -> SharedString {
    let count = |words, count: usize| tr_with(words, &[("count", &count)], cx);
    match (report.resumed.len(), report.skipped.len()) {
        (0, 0) => tr("This start found no thread that was cut off.", cx),
        (1, 0) => tr("This start resumed 1 thread.", cx),
        (resumed, 0) => count("This start resumed {count} threads.", resumed),
        (0, 1) => tr("This start left 1 thread as it was.", cx),
        (0, skipped) => count("This start left {count} threads as they were.", skipped),
        (resumed, skipped) => tr_with("This start resumed {resumed} and left {skipped} as they were.", &[("resumed", &resumed), ("skipped", &skipped)], cx),
    }
}

/// The wait before the run after `failures` failed ones in a row: from half a minute, doubled each time up to a quarter
/// of an hour, and never under the interval, as T3 Code paces a remote that does not answer.
pub fn failure_delay(failures: u32, every: Duration) -> Duration {
    let wait = 30u64.saturating_mul(1 << failures.saturating_sub(1).min(10)).min(15 * 60);
    if failures == 0 { every } else { every.max(Duration::from_secs(wait)) }
}
