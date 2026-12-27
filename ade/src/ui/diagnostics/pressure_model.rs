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

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [PressureKind; 4] = [PressureKind::Memory, PressureKind::Disk, PressureKind::Cpu, PressureKind::Io];
    const NOW: u64 = 1_800_000_000_000;

    fn report(host: &str, kind: PressureKind, since: Option<u64>) -> Warning {
        Warning { host: host.into(), label: host.into(), pressure: HostPressure { notices: vec![PressureNotice { kind, since }], agents: Vec::new() } }
    }

    fn hosts(warnings: &[Warning]) -> Vec<(String, PressureKind)> {
        warnings.iter().flat_map(|warning| warning.pressure.notices.iter().map(|notice| (warning.host.clone(), notice.kind))).collect()
    }

    #[test]
    fn hiding_an_episode_never_hides_another_issue_or_another_computer() {
        for kind in KINDS {
            let current = report("a", kind, Some(100));
            let hidden = dismiss(Vec::new(), std::slice::from_ref(&current), Hiding::UntilClear, NOW, 0);
            assert!(visible(std::slice::from_ref(&current), &hidden, NOW + 1).is_empty());
            let others: Vec<Warning> = KINDS.into_iter().filter(|other| *other != kind).map(|other| report("a", other, Some(100))).collect();
            let all: Vec<Warning> = std::iter::once(current).chain(others.clone()).collect();
            assert_eq!(hosts(&visible(&all, &hidden, NOW + 1)), hosts(&others));
            let next = [report("a", kind, Some(101)), report("b", kind, Some(100))];
            assert_eq!(visible(&next, &hidden, NOW + 1).len(), 2);
        }
    }

    #[test]
    fn an_hour_hides_every_shown_kind_and_its_return_too() {
        let shown = [report("a", PressureKind::Cpu, Some(100)), report("b", PressureKind::Disk, Some(100))];
        let saved = read(&serde_json::to_string(&dismiss(Vec::new(), &shown, Hiding::Hour, NOW, 0)).unwrap());
        assert!(visible(&[report("a", PressureKind::Cpu, Some(555)), shown[1].clone()], &saved, NOW + HOUR - 1).is_empty());
        assert_eq!(visible(&shown, &saved, NOW + HOUR).len(), 2);
        assert_eq!(visible(&[report("b", PressureKind::Memory, Some(1))], &saved, NOW + 1).len(), 1);
        assert_eq!((next(&saved, NOW), next(&saved, NOW + HOUR)), (Some(NOW + HOUR), None));
    }

    #[test]
    fn tomorrow_is_nine_on_the_local_calendar_even_when_the_clock_changes() {
        // Warsaw loses an hour in the night of 28 March 2026.
        let now: jiff::Zoned = "2026-03-28T21:30:46[Europe/Warsaw]".parse().unwrap();
        let nine: jiff::Zoned = "2026-03-29T09:00:00[Europe/Warsaw]".parse().unwrap();
        let until = tomorrow(now);
        assert_eq!(until, nine.timestamp().as_millisecond() as u64);
        assert_eq!(dismiss(Vec::new(), &[report("a", PressureKind::Io, Some(1))], Hiding::Tomorrow, NOW, until)[0].until, Some(until));
    }

    #[test]
    fn an_older_computer_offers_a_time_only_and_a_damaged_store_is_ignored() {
        let (modern, old) = (report("a", PressureKind::Memory, Some(1)), report("b", PressureKind::Disk, None));
        assert!(can_hide_until_clear(std::slice::from_ref(&modern)) && !can_hide_until_clear(&[modern, old.clone()]));
        assert_eq!(dismiss(Vec::new(), &[old], Hiding::UntilClear, NOW, 0)[0].until, Some(NOW + HOUR));
        assert!(read("{broken").is_empty());
        assert!(read(r#"[null,{},{"kind":"io","host":"a","until":null}]"#).is_empty());
    }
}
