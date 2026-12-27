//! How the transcript writes times and amounts (`transcript-status.tsx`, `clock` and `count` of `thread-view.tsx`).

use gpui_kit::{App, SharedString};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::i18n;

/// Milliseconds since the epoch.
pub fn now() -> u64 {
    ade_core::store::now_ms()
}

/// How long a turn took, as T3 Code's `formatDuration` (packages/shared/src/orchestrationTiming.ts): "63ms", "9.2s",
/// "12s", "1m 5s", "1h 2m 3s".
pub fn duration(ms: f64) -> String {
    if !ms.is_finite() || ms < 0. {
        return "0ms".into();
    }
    if ms < 1_000. {
        return format!("{}ms", ms.round().max(1.));
    }
    if ms < 10_000. {
        return format!("{}s", (ms / 100.).round() / 10.);
    }
    // The unit is chosen after rounding, so 59.5 seconds never reads "60s".
    let total = (ms / 1_000.).round() as u64;
    if total < 60 {
        return format!("{total}s");
    }
    let (hours, minutes, seconds) = (total / 3_600, total % 3_600 / 60, total % 60);
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if minutes > 0 {
        parts.push(format!("{minutes}m"));
    }
    if seconds > 0 || minutes > 0 {
        parts.push(format!("{seconds}s"));
    }
    parts.join(" ")
}

/// The clock of a turn still running, as T3 Code's `formatWorkingTimerNow`: whole seconds, "3s", then "1m 5s".
pub fn working_for(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds < 60 { format!("{seconds}s") } else { duration((seconds * 1000) as f64) }
}

/// Token counts as 950, 14k, 1.2M.
pub fn count(tokens: u64) -> String {
    match tokens {
        0..=999 => tokens.to_string(),
        1_000..=999_499 => format!("{}k", (tokens as f64 / 1_000.).round()),
        _ => format!("{:.1}M", tokens as f64 / 1e6),
    }
}

/// When a prompt was sent, as T3 Code stamps its rows: the time on its day, "yesterday at" it, or after the date.
pub fn clock(at: u64, now: u64, cx: &App) -> SharedString {
    let time = i18n::time_of_day(at, false, cx);
    let zone = TimeZone::system();
    let day = |at: u64| Timestamp::from_millisecond(at as i64).ok().map(|at| at.to_zoned(zone.clone()).date());
    let (Some(sent), Some(today)) = (day(at), day(now)) else { return time.into() };
    if sent >= today {
        return time.into();
    }
    if sent.tomorrow().is_ok_and(|next| next == today) {
        return format!("yesterday at {time}").into();
    }
    if sent.year() == today.year() { format!("{}/{} {time}", sent.month(), sent.day()) } else { format!("{}/{}/{} {time}", sent.month(), sent.day(), sent.year()) }.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_turn_reads_as_t3_codes_format_duration() {
        for (ms, text) in
            [(63., "63ms"), (0.2, "1ms"), (5_000., "5s"), (9_240., "9.2s"), (12_400., "12s"), (59_600., "1m 0s"), (65_000., "1m 5s"), (3_723_000., "1h 2m 3s"), (7_200_000., "2h"), (-1., "0ms")]
        {
            assert_eq!(duration(ms), text);
        }
    }

    #[test]
    fn a_running_turn_counts_whole_seconds_as_t3_codes_working_timer() {
        for (ms, text) in [(999, "0s"), (3_900, "3s"), (59_999, "59s"), (65_500, "1m 5s")] {
            assert_eq!(working_for(ms), text);
        }
    }

    #[test]
    fn tokens_are_counted_in_thousands_and_millions() {
        for (tokens, text) in [(950, "950"), (14_200, "14k"), (999_499, "999k"), (999_500, "1.0M"), (1_234_000, "1.2M")] {
            assert_eq!(count(tokens), text);
        }
    }
}
