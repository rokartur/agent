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
        Trigger::Opened { project, query, labels, .. } | Trigger::PullRequest { project, query, labels, .. } => {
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
        Trigger::Interval { .. } | Trigger::Once { .. } | Trigger::Thread { .. } => Ok(()),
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
/// empty, in this computer's. A webhook or an event asks for none, and a one-time task for none once it ran.
pub fn next(trigger: &Trigger, zone: &str, anchor: u64, ran: bool) -> Option<u64> {
    let after = |cron: Cron| if zone.is_empty() { cron.next_after(anchor) } else { cron.next_in(anchor, &Zone::named(zone).ok()?) };
    match trigger {
        Trigger::Interval { every_ms } => Some(anchor.saturating_add((*every_ms).max(1))),
        Trigger::FixedTime { time_of_day, weekdays } => fixed_cron(time_of_day, weekdays).ok().and_then(after),
        Trigger::Cron { cron } => Cron::parse(cron).ok().and_then(after),
        Trigger::Once { run_at } => (!ran).then_some(*run_at),
        Trigger::Opened { .. } | Trigger::PullRequest { .. } | Trigger::Thread { .. } | Trigger::Webhook { .. } => None,
    }
}

/// This computer's offset from UTC at `now`, in minutes.
pub fn utc_offset_minutes(now: u64) -> i32 {
    (ade_core::wake::local(now / 1000).offset / 60) as i32
}
