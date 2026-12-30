//! Device-local reminders, one per computer and condition. Episode IDs come from that computer, deadlines from this
//! device. No machine name or session identifier is written to storage.

use ade_host::diagnostics::pressure::{HostPressure, PressureKind, PressureNotice};
use serde::{Deserialize, Serialize};

/// The key and the shape are the web interface's.
pub const KEY: &str = "ade.host-pressure.hide.v1";
/// How many hidden notices are kept.
const KEPT: usize = 256;
const HOUR: u64 = 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hiding {
    UntilClear,
    Hour,
    Tomorrow,
}

/// What a computer is short of.
#[derive(Clone, Debug)]
pub struct Warning {
    pub host: String,
    pub label: String,
    pub pressure: HostPressure,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hidden {
    host: String,
    kind: PressureKind,
    since: Option<u64>,
    until: Option<u64>,
}

/// The hidden notices as they are stored; what does not read is left out.
pub fn read(text: &str) -> Vec<Hidden> {
    let Ok(serde_json::Value::Array(entries)) = serde_json::from_str(text) else { return Vec::new() };
    let read = entries.into_iter().filter_map(|entry| serde_json::from_value::<Hidden>(entry).ok()).filter(|hidden| hidden.until.is_some() || hidden.since.is_some());
    last(read.collect())
}

fn last(mut hidden: Vec<Hidden>) -> Vec<Hidden> {
    hidden.drain(..hidden.len().saturating_sub(KEPT));
    hidden
}

fn hides(hidden: &Hidden, host: &str, notice: &PressureNotice, now: u64) -> bool {
    hidden.host == host
        && hidden.kind == notice.kind
        && match hidden.until {
            Some(until) => now < until,
            None => hidden.since == notice.since,
        }
}

pub fn visible(reports: &[Warning], hidden: &[Hidden], now: u64) -> Vec<Warning> {
    let shown = reports.iter().map(|report| {
        let notices = report.pressure.notices.iter().filter(|notice| !hidden.iter().any(|hidden| hides(hidden, &report.host, notice, now)));
        Warning { pressure: HostPressure { notices: notices.cloned().collect(), agents: report.pressure.agents.clone() }, ..report.clone() }
    });
    shown.filter(|report| !report.pressure.notices.is_empty()).collect()
}

/// An older computer does not say which episode a notice belongs to.
pub fn can_hide_until_clear(reports: &[Warning]) -> bool {
    reports.iter().all(|report| report.pressure.notices.iter().all(|notice| notice.since.is_some()))
}

/// What is hidden once `shown` is too. `tomorrow` is nine o'clock of the next day here.
pub fn dismiss(hidden: Vec<Hidden>, shown: &[Warning], choice: Hiding, now: u64, tomorrow: u64) -> Vec<Hidden> {
    let added = shown.iter().flat_map(|report| {
        report.pressure.notices.iter().map(|notice| Hidden {
            host: report.host.clone(),
            kind: notice.kind,
            since: notice.since,
            until: match choice {
                Hiding::Tomorrow => Some(tomorrow),
                Hiding::Hour => Some(now + HOUR),
                Hiding::UntilClear => notice.since.is_none().then_some(now + HOUR),
            },
        })
    });
    let added: Vec<Hidden> = added.collect();
    let kept = hidden.into_iter().filter(|old| old.until.is_none_or(|until| until > now) && !added.iter().any(|new| new.host == old.host && new.kind == old.kind));
    let mut all: Vec<Hidden> = kept.collect();
    all.extend(added);
    last(all)
}

/// When the next hidden notice shows again.
pub fn next(hidden: &[Hidden], now: u64) -> Option<u64> {
    hidden.iter().filter_map(|hidden| hidden.until).filter(|until| *until > now).min()
}

/// Nine o'clock tomorrow in the local time, also on a day the clock changes.
pub fn tomorrow(now: jiff::Zoned) -> u64 {
    let nine = now.tomorrow().and_then(|day| day.date().at(9, 0, 0, 0).to_zoned(now.time_zone().clone()));
    nine.map_or(0, |nine| nine.timestamp().as_millisecond().max(0) as u64)
}
