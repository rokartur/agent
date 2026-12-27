//! When a task is next due. The fixed times and cron fields are read in the task's or this computer's time zone by
//! `ade_core::wake::Cron`, the same reader the app's older schedules use. The clock is always an argument, so a test
//! moves it.

use ade_core::wake::{Cron, Zone};

use super::model::{Filter, FilterOp, MAX_COALESCE_SECONDS, MAX_FILTERS, MIN_COALESCE_SECONDS, MIN_INTERVAL_MS, Trigger};
use super::webhook;

/// A workflow's daily run that was missed by more than this is skipped instead of run late.
pub const DAILY_GRACE_MS: u64 = 10 * 60 * 1000;

/// `HH:MM`, from 0:00 to 23:59.
pub fn time_of_day(text: &str) -> Result<(u32, u32), String> {
    let bad = || format!("\"{text}\" is not a time of day. Use HH:MM, such as 09:30.");
    let (hour, minute) = text.trim().split_once(':').ok_or_else(bad)?;
    let digits = |part: &str, most: usize| !part.is_empty() && part.len() <= most && part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(hour, 2) || !digits(minute, 2) || minute.len() != 2 {
        return Err(bad());
    }
    let (hour, minute) = (hour.parse::<u32>().map_err(|_| bad())?, minute.parse::<u32>().map_err(|_| bad())?);
    if hour > 23 || minute > 59 {
        return Err(bad());
    }
    Ok((hour, minute))
}

fn fixed_cron(time: &str, weekdays: &[u8]) -> Result<Cron, String> {
    let (hour, minute) = time_of_day(time)?;
    if let Some(day) = weekdays.iter().find(|day| **day > 6) {
        return Err(format!("{day} is not a weekday. Use 0 for Sunday to 6 for Saturday."));
    }
    let days = if weekdays.is_empty() { "*".to_string() } else { weekdays.iter().map(u8::to_string).collect::<Vec<_>>().join(",") };
    Cron::parse(&format!("{minute} {hour} * * {days}"))
}

/// The zone of a task: empty, or a name the zone database has.
pub fn validate_zone(zone: &str) -> Result<(), String> {
    if zone.is_empty() { Ok(()) } else { Zone::named(zone).map(|_| ()) }
}

/// Refuses a schedule that could never run or that the form could not show again.
pub fn validate(trigger: &Trigger) -> Result<(), String> {
    match trigger {
        Trigger::Interval { every_ms } if *every_ms < MIN_INTERVAL_MS => Err("A task repeats every minute at the shortest.".into()),
        Trigger::Opened { project, query, labels, .. } => {
            if !std::path::Path::new(project).is_absolute()
                || query.len() > 1024
                || query.contains('\0')
                || labels.len() > 32
                || labels.iter().any(|label| label.trim().is_empty() || label.len() > 128)
            {
                return Err("A tracker trigger requires an absolute project path, a short query and at most 32 labels.".into());
            }
            Ok(())
        }
        Trigger::Interval { .. } | Trigger::Once { .. } => Ok(()),
        Trigger::FixedTime { time_of_day, weekdays } => fixed_cron(time_of_day, weekdays).map(|_| ()),
        Trigger::Cron { cron } => Cron::parse(cron).map(|_| ()),
        Trigger::Webhook { signature, replay_key, coalesce_key, coalesce_window_seconds, filters } => {
            if let Some(signature) = signature
                && signature.header.trim().is_empty()
            {
                return Err("Name the header that carries the signature, such as x-hub-signature-256.".into());
            }
            for (name, key) in [("Duplicate request key", replay_key), ("Coalesce key", coalesce_key)] {
                if let Some(key) = key
                    && !webhook::is_key_template(key)
                {
                    return Err(format!("{name} needs a request placeholder, such as {{{{body.id}}}} or {{{{headers.x-github-delivery}}}}."));
                }
            }
            if let Some(seconds) = coalesce_window_seconds
                && !(MIN_COALESCE_SECONDS..=MAX_COALESCE_SECONDS).contains(seconds)
            {
                return Err(format!("The coalesce window is {MIN_COALESCE_SECONDS} to {MAX_COALESCE_SECONDS} seconds."));
            }
            if filters.len() > MAX_FILTERS {
                return Err(format!("A task takes {MAX_FILTERS} filters at most."));
            }
            filters.iter().enumerate().try_for_each(|(index, filter)| validate_filter(filter).map_err(|error| format!("Filter {}: {error}", index + 1)))
        }
    }
}

fn validate_filter(filter: &Filter) -> Result<(), String> {
    let root = filter.path.split('.').next().unwrap_or("");
    if !matches!(root, "body" | "headers" | "query") || filter.path != filter.path.trim() {
        return Err("the path starts with body, headers or query, such as headers.x-github-event.".into());
    }
    match (filter.op, filter.values.len()) {
        (FilterOp::Exists, 0) | (FilterOp::Equals | FilterOp::NotEquals | FilterOp::StartsWith, 1) => Ok(()),
        (FilterOp::IsOneOf, count) if count > 0 && filter.values.iter().all(|value| !value.is_empty() && !value.contains(',') && value == value.trim()) => Ok(()),
        (FilterOp::Exists, _) => Err("\"exists\" takes no value.".into()),
        (FilterOp::IsOneOf, _) => Err("\"is one of\" takes values without commas or spaces around them.".into()),
        _ => Err("this comparison takes one value.".into()),
    }
}

/// The first time after `anchor` the trigger asks for a run, with its fixed times read in `zone` or, when that is
/// empty, in this computer's. A webhook asks for none, and a one-time task for none once it ran.
pub fn next(trigger: &Trigger, zone: &str, anchor: u64, ran: bool) -> Option<u64> {
    let after = |cron: Cron| if zone.is_empty() { cron.next_after(anchor) } else { cron.next_in(anchor, &Zone::named(zone).ok()?) };
    match trigger {
        Trigger::Interval { every_ms } => Some(anchor.saturating_add((*every_ms).max(1))),
        Trigger::FixedTime { time_of_day, weekdays } => fixed_cron(time_of_day, weekdays).ok().and_then(after),
        Trigger::Cron { cron } => Cron::parse(cron).ok().and_then(after),
        Trigger::Once { run_at } => (!ran).then_some(*run_at),
        Trigger::Opened { .. } => Some(anchor.saturating_add(60_000)),
        Trigger::Webhook { .. } => None,
    }
}

/// This computer's offset from UTC at `now`, in minutes.
pub fn utc_offset_minutes(now: u64) -> i32 {
    (ade_core::wake::local(now / 1000).offset / 60) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automations::model::{Encoding, Signature};

    /// 2026-06-01 00:00 UTC, a Monday.
    #[cfg(unix)]
    const MONDAY: u64 = 1_780_272_000_000;

    /// Sets the zone the fixed times are read in. Every test that sets one sets the same, so they can share a process.
    #[cfg(unix)]
    fn utc() {
        unsafe extern "C" {
            fn tzset();
        }
        unsafe {
            std::env::set_var("TZ", "UTC");
            tzset();
        }
    }

    #[test]
    fn an_interval_counts_from_the_anchor_and_refuses_less_than_a_minute() {
        assert_eq!(next(&Trigger::Interval { every_ms: 90_000 }, "", 1_000, false), Some(91_000));
        assert!(validate(&Trigger::Interval { every_ms: 59_999 }).is_err());
        assert!(validate(&Trigger::Interval { every_ms: 60_000 }).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_fixed_time_runs_at_its_local_minute_on_its_weekdays() {
        utc();
        let weekdays = Trigger::FixedTime { time_of_day: "09:30".into(), weekdays: vec![1, 3] };
        let first = next(&weekdays, "", MONDAY, false).unwrap();
        assert_eq!(first, MONDAY + (9 * 60 + 30) * 60_000, "Monday 09:30");
        assert_eq!(next(&weekdays, "", first, false), Some(first + 2 * 24 * 3_600_000), "then Wednesday, not Tuesday");
        let daily = Trigger::FixedTime { time_of_day: "9:30".into(), weekdays: Vec::new() };
        assert_eq!(next(&daily, "", first, false), Some(first + 24 * 3_600_000));
    }

    #[test]
    fn a_time_of_day_is_two_numbers_in_range() {
        assert_eq!(time_of_day("00:00"), Ok((0, 0)));
        assert_eq!(time_of_day("23:59"), Ok((23, 59)));
        for bad in ["24:00", "12:60", "12", "12:5", "ab:cd", "", "1:2:3", "+1:30", "123:00"] {
            assert!(time_of_day(bad).is_err(), "{bad}");
        }
        assert!(validate(&Trigger::FixedTime { time_of_day: "09:30".into(), weekdays: vec![7] }).is_err());
    }

    #[test]
    fn a_one_time_task_is_due_at_its_time_until_it_ran() {
        let once = Trigger::Once { run_at: 5_000 };
        assert_eq!(next(&once, "", 9_000, false), Some(5_000), "a time that passed is still due");
        assert_eq!(next(&once, "", 9_000, true), None);
    }

    #[cfg(unix)]
    #[test]
    fn cron_fields_are_checked_and_a_webhook_has_no_time() {
        utc();
        assert!(validate(&Trigger::Cron { cron: "*/5 * * *".into() }).is_err());
        assert_eq!(next(&Trigger::Cron { cron: "0 12 * * *".into() }, "", MONDAY, false), Some(MONDAY + 12 * 3_600_000));
        let webhook = Trigger::Webhook { signature: None, replay_key: None, coalesce_key: None, coalesce_window_seconds: None, filters: Vec::new() };
        assert_eq!(next(&webhook, "", MONDAY, false), None);
        assert!(validate(&webhook).is_ok());
    }

    #[test]
    fn a_task_keeps_its_own_zone_when_the_clocks_change() {
        let nine = Trigger::FixedTime { time_of_day: "09:00".into(), weekdays: Vec::new() };
        // Warsaw is UTC+1 until 2026-03-29 01:00 UTC, then UTC+2.
        let saturday = 1_774_656_000_000;
        assert_eq!(next(&nine, "Europe/Warsaw", saturday, false), Some(saturday + 8 * 3_600_000), "09:00 is 08:00 UTC");
        let first = saturday + 8 * 3_600_000;
        assert_eq!(next(&nine, "Europe/Warsaw", first, false), Some(first + 23 * 3_600_000), "the next 09:00 is 23 hours later");
        let hidden = Trigger::Cron { cron: "30 2 * * *".into() };
        assert_eq!(next(&hidden, "Europe/Warsaw", first, false), Some(1_774_746_000_000), "02:30 does not exist that night: it runs at 03:00");
        assert!(validate_zone("Mars/Base").is_err() && validate_zone("").is_ok());
        assert_eq!(next(&nine, "Mars/Base", first, false), None);
    }

    #[test]
    fn a_webhook_trigger_refuses_what_it_could_not_apply() {
        let webhook = |change: &dyn Fn(&mut Trigger)| {
            let mut trigger = Trigger::Webhook { signature: None, replay_key: None, coalesce_key: None, coalesce_window_seconds: None, filters: Vec::new() };
            change(&mut trigger);
            validate(&trigger)
        };
        let filter = |path: &str, op, values: &[&str]| Filter { path: path.into(), op, values: values.iter().map(|value| value.to_string()).collect() };
        assert!(
            webhook(&|trigger| if let Trigger::Webhook { signature, .. } = trigger {
                *signature = Some(Signature { header: " ".into(), encoding: Encoding::Hex, prefix: String::new() })
            })
            .is_err()
        );
        assert!(
            webhook(&|trigger| if let Trigger::Webhook { replay_key, .. } = trigger {
                *replay_key = Some("fixed".into())
            })
            .is_err(),
            "a key without a placeholder would drop every request after the first"
        );
        assert!(
            webhook(&|trigger| if let Trigger::Webhook { replay_key, .. } = trigger {
                *replay_key = Some("{{body.id}}".into())
            })
            .is_ok()
        );
        assert!(
            webhook(&|trigger| if let Trigger::Webhook { coalesce_window_seconds, .. } = trigger {
                *coalesce_window_seconds = Some(9)
            })
            .is_err()
        );
        assert!(
            webhook(&|trigger| if let Trigger::Webhook { coalesce_window_seconds, .. } = trigger {
                *coalesce_window_seconds = Some(3600)
            })
            .is_ok()
        );
        let set = |filters: Vec<Filter>| {
            webhook(&move |trigger| {
                if let Trigger::Webhook { filters: slot, .. } = trigger {
                    *slot = filters.clone()
                }
            })
        };
        assert!(set(vec![filter("headers.x-github-event", FilterOp::Equals, &["pull_request"])]).is_ok());
        assert!(set(vec![filter("body.action", FilterOp::IsOneOf, &["opened", "reopened"])]).is_ok());
        assert!(set(vec![filter("body.action", FilterOp::IsOneOf, &["a,b"])]).is_err());
        assert!(set(vec![filter("body.action", FilterOp::Exists, &["x"])]).is_err());
        assert!(set(vec![filter("action", FilterOp::Exists, &[])]).unwrap_err().starts_with("Filter 1:"));
        assert!(set(vec![filter("body.a", FilterOp::Exists, &[]); 17]).is_err());
    }
}
