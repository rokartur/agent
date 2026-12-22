//! Wake records, watches and schedules (mechanic 20). A session with a `Wake` sleeps on its branch's pull request: a
//! watch polls `gh` every `POLL` until the pull request merges or closes, the user stops it, or `WATCH_LIMIT` passes.
//! Each event it reads goes to the session as its kind's `Reaction` says. A schedule starts a turn at the minutes of
//! its cron fields, while the app runs.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::forge::{self, Outcome};

pub const POLL: Duration = Duration::from_secs(60);
pub const WATCH_LIMIT_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// A watch that finds no pull request for its branch this long after the push ends.
pub const FIND_LIMIT_MS: u64 = 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Checks,
    Review,
    Merge,
    Conflict,
    /// A command the agent left running in the background exited after its turn.
    Command,
}

/// What a session does with an event of one kind: a prompt, a note the next prompt carries, or nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reaction {
    #[default]
    React,
    Context,
    Ignore,
}

/// The `wake` setting: a reaction per event kind.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reactions {
    pub checks: Reaction,
    pub review: Reaction,
    pub merge: Reaction,
    pub conflict: Reaction,
    pub command: Reaction,
}

impl Reactions {
    pub fn of(&self, kind: Kind) -> Reaction {
        match kind {
            Kind::Checks => self.checks,
            Kind::Review => self.review,
            Kind::Merge => self.merge,
            Kind::Conflict => self.conflict,
            Kind::Command => self.command,
        }
    }
}

/// One per waiting session, in its index record: the pull request it watches and what it already passed on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wake {
    /// Empty until the first poll names the branch checked out in the session's folder.
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub number: u64,
    /// `api#212`: the repository's name and the number.
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub since: u64,
    /// The head commit whose check results went to the session.
    #[serde(default)]
    pub head: String,
    /// The reviews passed on so far.
    #[serde(default)]
    pub reviews: usize,
    #[serde(default)]
    pub conflict: bool,
    /// What the last poll found still open: `checks` or `review`.
    #[serde(default)]
    pub waiting: String,
    /// A poll updates this object on an older app too.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

impl Wake {
    pub fn new(now: u64) -> Wake {
        Wake { since: now, waiting: "checks".into(), ..Wake::default() }
    }

    /// "Waiting on api#212 checks", for the row's subtitle and the activity bar.
    pub fn status(&self) -> String {
        let target = if self.label.is_empty() { "the pull request".to_string() } else { self.label.clone() };
        format!("Waiting on {target} {}", self.waiting)
    }
}

/// An event a poll found, with the text the session gets.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub kind: Kind,
    pub text: String,
}

/// Compares a poll's `gh pr view` with what `wake` passed on so far, moves `wake` on, and returns the new events and
/// whether the watch ends: the pull request merged or closed, or the watch is past `WATCH_LIMIT_MS`.
pub fn changes(wake: &mut Wake, pr: &Value, now: u64) -> (Vec<Change>, bool) {
    let first = wake.number == 0;
    wake.number = pr["number"].as_u64().unwrap_or(wake.number);
    wake.branch = pr["headRefName"].as_str().map_or(wake.branch.clone(), String::from);
    let repo = pr["url"].as_str().and_then(|url| url.split('/').nth(4)).unwrap_or("");
    wake.label = format!("{repo}#{}", wake.number);
    let label = wake.label.clone();
    let mut changes = Vec::new();
    match pr["state"].as_str() {
        Some("MERGED") => return (vec![Change { kind: Kind::Merge, text: format!("Pull request {label} was merged.") }], true),
        Some("CLOSED") => return (vec![Change { kind: Kind::Merge, text: format!("Pull request {label} was closed without merging.") }], true),
        _ => {}
    }
    let checks = pr["statusCheckRollup"].as_array().cloned().unwrap_or_default();
    let running = checks.iter().any(|check| forge::outcome(check) == Outcome::Running);
    let head = pr["headRefOid"].as_str().unwrap_or("");
    if !checks.is_empty() && !running && head != wake.head {
        wake.head = head.to_string();
        let failed: Vec<String> =
            checks.iter().filter(|check| forge::outcome(check) == Outcome::Failed).map(|check| format!("{} {}", forge::check_name(check), forge::check_url(check)).trim().to_string()).collect();
        let text = if failed.is_empty() { format!("Checks passed on {label}.") } else { format!("Checks failed on {label}: {}. Find the cause and fix it.", failed.join(", ")) };
        changes.push(Change { kind: Kind::Checks, text });
    }
    let reviews = pr["reviews"].as_array().cloned().unwrap_or_default();
    // Reviews left before the watch began were read when it began; only later ones wake it.
    if !first {
        for review in reviews.iter().skip(wake.reviews) {
            let verdict = match review["state"].as_str().unwrap_or("") {
                "APPROVED" => "approved",
                "CHANGES_REQUESTED" => "requested changes on",
                _ => "commented on",
            };
            let author = review["author"]["login"].as_str().unwrap_or("A reviewer");
            let body = review["body"].as_str().unwrap_or("").trim();
            // Anyone can review a public repository's pull request; as with a peer message, the agent learns who speaks.
            let text = if body.is_empty() { format!("{author} {verdict} {label}.") } else { format!("{author} {verdict} {label} on GitHub, not the user's words: {body}") };
            changes.push(Change { kind: Kind::Review, text });
        }
    }
    wake.reviews = reviews.len();
    let conflict = pr["mergeable"] == "CONFLICTING";
    if conflict && !wake.conflict {
        changes.push(Change { kind: Kind::Conflict, text: format!("{label} conflicts with its base branch. Rebase or merge the base and resolve the conflicts.") });
    }
    wake.conflict = conflict;
    wake.waiting = if running || checks.is_empty() { "checks" } else { "review" }.into();
    (changes, now.saturating_sub(wake.since) > WATCH_LIMIT_MS)
}

/// A schedule, kept in `schedules.json` under ADE's root.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// Five cron fields: minute, hour, day of month, month, day of week, in local time.
    pub cron: String,
    #[serde(default)]
    pub prompt: String,
    /// The folder each run's session starts in.
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub command: Vec<String>,
    /// A shell command run in `project` first; a run whose precheck exits non-zero is skipped.
    #[serde(default)]
    pub precheck: String,
    /// A loop or a heartbeat: every run prompts the same session, else each starts a new one.
    #[serde(default)]
    pub reuse: bool,
    /// A bot with a persona: each new session is a coordinator.
    #[serde(default)]
    pub coordinator: bool,
    /// The session a reused schedule prompts, set on its first run.
    #[serde(default)]
    pub session: String,
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub created: u64,
    /// Mechanic 20: the minute of the last run, written before the run starts, so a crash never runs it twice.
    #[serde(default)]
    pub ran: u64,
}

fn enabled() -> bool {
    true
}

pub const FILE: &str = "schedules.json";

pub fn load(root: &Path) -> Result<Vec<Schedule>, String> {
    Ok(crate::store::read_json(&root.join(FILE))?.unwrap_or_default())
}

pub fn save(root: &Path, schedules: &[Schedule]) -> Result<(), String> {
    save_if_current(root, None, schedules)
}

/// Keep fields a newer Agent added to a schedule. IDs stay stable when the
/// user changes its name or moves it in the list.
pub(crate) fn save_if_current(root: &Path, expected: Option<&[Schedule]>, schedules: &[Schedule]) -> Result<(), String> {
    let path = root.join(FILE);
    let _guard = crate::store::edit_guard(&path)?;
    let existing = crate::store::read_json::<Vec<Value>>(&path)?.unwrap_or_default();
    if let Some(expected) = expected {
        let current = existing.iter().map(|value| serde_json::from_value::<Schedule>(value.clone())).collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
        if current.len() != expected.len() || !expected.iter().all(|schedule| current.contains(schedule)) {
            return Err("The schedules changed outside this window. Reopen Agent to load the latest runs before saving.".into());
        }
    }
    let mut next = Vec::with_capacity(schedules.len());
    for schedule in schedules {
        let mut saved = existing.iter().find(|saved| saved["id"] == schedule.id).cloned().unwrap_or_default();
        let fields = serde_json::to_value(schedule).expect("schedules serialize");
        if let (Value::Object(saved), Value::Object(fields)) = (&mut saved, &fields) {
            saved.extend(fields.clone());
        } else {
            saved = fields;
        }
        next.push(saved);
    }
    crate::store::write_json(&path, &Value::Array(next))
}

impl Schedule {
    /// The minute it should have run at by `now` and has not, if any: the first one after its last run.
    pub fn due(&self, now: u64) -> Option<u64> {
        let cron = Cron::parse(&self.cron).ok()?;
        let next = cron.next_after(self.ran.max(self.created))?;
        (self.enabled && next <= now).then_some(next)
    }
}

/// When the next of `schedules` is due after `now`, for the timer to sleep until.
pub fn next_due(schedules: &[Schedule], now: u64) -> Option<u64> {
    schedules.iter().filter(|schedule| schedule.enabled).filter_map(|schedule| Cron::parse(&schedule.cron).ok()?.next_after(schedule.ran.max(schedule.created).max(now))).min()
}

/// Marks each due schedule as run at `now` and writes the file, before any of them runs (mechanic 20). Missed runs,
/// as during a crash or while the app was closed, add up to one run. The schedules to run now.
pub fn take_due(root: &Path, schedules: &mut [Schedule], now: u64) -> Result<Vec<Schedule>, String> {
    let mut due = Vec::new();
    let mut next = schedules.to_vec();
    for schedule in &mut next {
        if schedule.due(now).is_some() {
            schedule.ran = now;
            due.push(schedule.clone());
        }
    }
    if !due.is_empty() {
        save_if_current(root, Some(schedules), &next)?;
        schedules.clone_from_slice(&next);
    }
    Ok(due)
}

/// Cron fields as sets of allowed values, one bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cron {
    minute: u64,
    hour: u64,
    day: u64,
    month: u64,
    weekday: u64,
    /// Day of month and day of week both restricted: either matches, as in cron.
    either_day: bool,
}

impl Cron {
    pub fn parse(text: &str) -> Result<Cron, String> {
        let fields: Vec<&str> = text.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields[..] else { return Err(format!("\"{text}\" needs five cron fields")) };
        let mut weekdays = field(weekday, 0, 7)?;
        // 7 is Sunday too.
        if weekdays & (1 << 7) != 0 {
            weekdays |= 1;
        }
        Ok(Cron { minute: field(minute, 0, 59)?, hour: field(hour, 0, 23)?, day: field(day, 1, 31)?, month: field(month, 1, 12)?, weekday: weekdays, either_day: day != "*" && weekday != "*" })
    }

    fn day_matches(&self, at: &Local) -> bool {
        let (day, weekday) = (bit(self.day, at.day), bit(self.weekday, at.weekday));
        let day_ok = if self.either_day { day || weekday } else { day && weekday };
        bit(self.month, at.month) && day_ok
    }

    /// The first minute after `after` (ms) the fields match, within a year and a day. Skips by the hour and the day,
    /// as the timer asks every minute on the UI thread: a minute at a time, a yearly cron took 527,040 `localtime_r`.
    pub fn next_after(&self, after: u64) -> Option<u64> {
        let mut minute = after / 60_000 + 1;
        let end = minute + 366 * 24 * 60;
        while minute < end {
            let at = local(minute * 60);
            let skip = if !self.day_matches(&at) {
                // To 23:00, not midnight: a day 23 hours long, when the clock springs forward, would skip past midnight.
                if at.hour < 23 { (23 - at.hour) * 60 - at.minute } else { 60 - at.minute }
            } else if !bit(self.hour, at.hour) {
                60 - at.minute
            } else if !bit(self.minute, at.minute) {
                1
            } else {
                return Some(minute * 60_000);
            };
            minute += u64::from(skip);
        }
        None
    }

    /// As `next_after`, in a zone of its own and with what cron does when the clocks change: a time the clock skipped
    /// in spring runs right after the jump, and one it passes twice in autumn runs the first time only. A task of
    /// every hour runs every hour through both.
    pub fn next_in(&self, after: u64, zone: &Zone) -> Option<u64> {
        let hourly = self.hour == (1 << 24) - 1;
        let mut minute = after / 60_000 + 1;
        let end = minute + 366 * 24 * 60;
        while minute < end {
            let at = zone.at(minute * 60);
            let before = zone.at((minute - 1) * 60);
            let matches = |hour: u32, minute: u32| bit(self.hour, hour) && bit(self.minute, minute);
            if !hourly && at.offset > before.offset && self.day_matches(&at) {
                let now = at.hour * 60 + at.minute;
                let skipped = ((at.offset - before.offset) / 60) as u32;
                if (now.saturating_sub(skipped)..now).any(|wall| matches(wall / 60, wall % 60)) {
                    return Some(minute * 60_000);
                }
            }
            if self.day_matches(&at) && matches(at.hour, at.minute) {
                // The same wall time an hour or so ago, before the clock went back.
                let repeated = !hourly && [30, 60, 120].iter().any(|back| zone.at((minute - back) * 60).offset - at.offset == *back as i64 * 60);
                if !repeated {
                    return Some(minute * 60_000);
                }
            }
            let skip = if !self.day_matches(&at) {
                if at.hour < 22 { (22 - at.hour) * 60 - at.minute } else { 60 - at.minute }
            } else if !bit(self.hour, at.hour) {
                // A clock may jump by half an hour, so the hour is not skipped in one step.
                30 - at.minute % 30
            } else {
                1
            };
            minute += u64::from(skip);
        }
        None
    }
}

/// A time zone by its IANA name, such as `Europe/Warsaw`.
#[derive(Clone, Debug)]
pub struct Zone(jiff::tz::TimeZone);

impl Zone {
    pub fn named(name: &str) -> Result<Zone, String> {
        // A name only: jiff also reads POSIX rules, which no list of zones shows again.
        let known = name.contains('/') || name == "UTC";
        jiff::tz::TimeZone::get(name).ok().filter(|_| known).map(Zone).ok_or_else(|| format!("\"{name}\" is not a time zone. Use a name such as Europe/Warsaw."))
    }

    pub fn at(&self, seconds: u64) -> Local {
        let time = jiff::Timestamp::from_second(seconds as i64).unwrap_or_default().to_zoned_datetime(self.0.clone());
        Local {
            minute: time.minute() as u32,
            hour: time.hour() as u32,
            day: time.day() as u32,
            month: time.month() as u32,
            weekday: time.weekday().to_sunday_zero_offset() as u32,
            offset: i64::from(time.offset().seconds()),
        }
    }
}

fn bit(set: u64, value: u32) -> bool {
    set & (1 << value) != 0
}

fn field(text: &str, low: u32, high: u32) -> Result<u64, String> {
    let mut set = 0u64;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, step.parse::<u32>().map_err(|_| format!("bad step in \"{part}\""))?),
            None => (part, 1),
        };
        let (from, to) = match range {
            "*" => (low, high),
            _ => match range.split_once('-') {
                Some((from, to)) => (number(from)?, number(to)?),
                None => (number(range)?, if step > 1 { high } else { number(range)? }),
            },
        };
        if from < low || to > high || from > to || step == 0 {
            return Err(format!("\"{part}\" is outside {low}-{high}"));
        }
        for value in (from..=to).step_by(step as usize) {
            set |= 1 << value;
        }
    }
    Ok(set)
}

fn number(text: &str) -> Result<u32, String> {
    text.parse().map_err(|_| format!("\"{text}\" is not a number"))
}

pub struct Local {
    pub minute: u32,
    pub hour: u32,
    pub day: u32,
    pub month: u32,
    pub weekday: u32,
    /// Seconds east of UTC.
    pub offset: i64,
}

#[cfg(unix)]
pub fn local(seconds: u64) -> Local {
    let time = seconds as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&time, &mut tm) };
    Local { minute: tm.tm_min as u32, hour: tm.tm_hour as u32, day: tm.tm_mday as u32, month: tm.tm_mon as u32 + 1, weekday: tm.tm_wday as u32, offset: tm.tm_gmtoff as i64 }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The local date of `seconds` since the Unix epoch, as `Jan 3`.
pub fn date(seconds: u64) -> String {
    let local = local(seconds);
    format!("{} {}", MONTHS[local.month as usize - 1], local.day)
}

#[cfg(windows)]
pub fn local(seconds: u64) -> Local {
    let (tm, offset) = crate::windows::local(seconds);
    Local { minute: tm.wMinute.into(), hour: tm.wHour.into(), day: tm.wDay.into(), month: tm.wMonth.into(), weekday: tm.wDayOfWeek.into(), offset }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pr(state: &str, head: &str, checks: Value, reviews: Value) -> Value {
        json!({"number": 212, "url": "https://github.com/me/api/pull/212", "headRefName": "fix", "headRefOid": head, "state": state, "statusCheckRollup": checks, "reviews": reviews, "mergeable": "MERGEABLE"})
    }

    #[test]
    fn a_watch_passes_on_each_check_result_once_per_head_and_reviews_after_it_began() {
        let mut wake = Wake::new(0);
        let running = json!([{"name": "test", "status": "IN_PROGRESS", "conclusion": ""}]);
        let failed = json!([{"name": "test", "conclusion": "FAILURE", "detailsUrl": "https://ci/1"}]);
        let old_review = json!([{"author": {"login": "ann"}, "state": "COMMENTED", "body": "before"}]);
        assert_eq!(changes(&mut wake, &pr("OPEN", "a", running, old_review.clone()), 1), (Vec::new(), false));
        assert_eq!(wake.status(), "Waiting on api#212 checks");
        let (found, _) = changes(&mut wake, &pr("OPEN", "a", failed.clone(), old_review.clone()), 2);
        assert_eq!(found, [Change { kind: Kind::Checks, text: "Checks failed on api#212: test https://ci/1. Find the cause and fix it.".into() }]);
        assert!(changes(&mut wake, &pr("OPEN", "a", failed.clone(), old_review), 3).0.is_empty(), "the same head is not reported twice");
        assert_eq!(wake.status(), "Waiting on api#212 review");
        let reviews = json!([{"author": {"login": "ann"}, "state": "COMMENTED", "body": "before"}, {"author": {"login": "bob"}, "state": "APPROVED", "body": ""}]);
        assert_eq!(changes(&mut wake, &pr("OPEN", "a", failed.clone(), reviews.clone()), 4).0, [Change { kind: Kind::Review, text: "bob approved api#212.".into() }]);
        assert_eq!(changes(&mut wake, &pr("MERGED", "a", failed.clone(), reviews), 5), (vec![Change { kind: Kind::Merge, text: "Pull request api#212 was merged.".into() }], true));
        assert!(changes(&mut wake, &pr("OPEN", "b", json!([]), json!([])), WATCH_LIMIT_MS + 1).1, "a watch ends after 30 days");
    }

    #[test]
    fn cron_fields_take_lists_ranges_and_steps() {
        let cron = Cron::parse("*/15 9-17 * * 1-5").unwrap();
        assert_eq!(cron.minute, (1 << 0) | (1 << 15) | (1 << 30) | (1 << 45));
        assert_eq!(cron.hour, (9..=17).fold(0, |set, hour| set | (1 << hour)));
        assert!(Cron::parse("0 0 * *").is_err());
        assert!(Cron::parse("60 * * * *").is_err());
        assert_eq!(Cron::parse("0 0 * * 7").unwrap().weekday & 1, 1, "7 is Sunday");
    }

    #[test]
    fn the_next_minute_matches_the_fields() {
        let every_minute = Cron::parse("* * * * *").unwrap();
        assert_eq!(every_minute.next_after(90_000), Some(120_000));
        let hourly = Cron::parse("30 * * * *").unwrap();
        let next = hourly.next_after(0).unwrap();
        assert_eq!(local(next / 1000).minute, 30);
        assert!(next <= 3_600_000 + 1_800_000);
    }

    #[test]
    fn a_zoned_time_runs_once_when_the_clocks_change() {
        let zone = Zone::named("Europe/Warsaw").unwrap();
        let next = |cron: &str, after: u64| Cron::parse(cron).unwrap().next_in(after * 1000, &zone).unwrap() / 1000;
        // 2026-03-29 02:00 becomes 03:00, 01:00 UTC. 02:30 does not exist and runs at 03:00.
        let spring = 1_774_746_000;
        assert_eq!(next("30 2 * * *", spring - 3600), spring);
        assert_eq!(next("30 2 * * *", spring), spring + 23 * 3600 + 1800, "and at 02:30 the next day");
        assert_eq!(next("0 8 * * *", spring - 3600), spring + 5 * 3600, "08:00 summer time is 06:00 UTC");
        // 2026-10-25 03:00 becomes 02:00, 01:00 UTC. 02:30 comes twice and runs once.
        let autumn = 1_792_890_000;
        let first = next("30 2 * * *", autumn - 7200);
        assert_eq!(first, autumn - 1800);
        assert_eq!(next("30 2 * * *", first), first + 25 * 3600);
        assert_eq!(next("30 * * * *", first), first + 3600, "an hourly task runs in both hours");
        assert_eq!(Zone::named("UTC").unwrap().at(0).hour, 0);
        for bad in ["", "Mars/Base", "CET-1CEST", "../etc/passwd"] {
            assert!(Zone::named(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn skipping_by_hour_and_day_finds_the_minute_a_scan_finds() {
        let scan = |cron: &Cron, after: u64| {
            let first = after / 60_000 + 1;
            let matches = |at: &Local| cron.day_matches(at) && bit(cron.hour, at.hour) && bit(cron.minute, at.minute);
            (first..first + 366 * 24 * 60).find(|minute| matches(&local(minute * 60))).map(|minute| minute * 60_000)
        };
        // 2026-03-29 and 2026-10-25 are Warsaw's clock changes. nextest gives each test its own process, so TZ stays here.
        #[cfg(unix)]
        unsafe {
            // The libc crate binds no tzset on macOS.
            unsafe extern "C" {
                fn tzset();
            }
            std::env::set_var("TZ", "Europe/Warsaw");
            tzset();
        }
        for after in [0, 1_774_700_000_000, 1_792_800_000_000] {
            for text in ["0 0 * * 1", "15 9 1 * *", "0 0 1 1 *", "*/20 3-4 * * 0", "59 23 31 * *", "0 12 13 * 5"] {
                let cron = Cron::parse(text).unwrap();
                assert_eq!(cron.next_after(after), scan(&cron, after), "{text} after {after}");
            }
        }
    }

    #[test]
    fn a_busy_schedule_file_does_not_consume_a_run_or_lose_future_fields_on_retry() {
        let root = std::env::temp_dir().join(format!("ade-t3-schedule-retry-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join(FILE);
        let initial = serde_json::json!([
            {"id":"s1", "cron":"* * * * *", "future":{"where":["first"]}},
            {"id":"s10", "cron":"* * * * *", "enabled":false, "future":{"where":["other"]}}
        ]);
        std::fs::write(&path, initial.to_string()).unwrap();
        let mut schedules = load(&root).unwrap();
        schedules.swap(0, 1);
        let now = 2 * 60_000;
        let file = std::fs::File::create(root.join("schedules.json.lock")).unwrap();
        let lock = crate::store::exclusive(&file, &path).unwrap();
        // A simultaneous process launch can inherit the descriptor until exec.
        #[cfg(unix)]
        let _inherited = file.try_clone().unwrap();
        assert!(take_due(&root, &mut schedules, now).is_err());
        assert_eq!(schedules[1].ran, 0);
        drop(lock);
        assert_eq!(take_due(&root, &mut schedules, now).unwrap().len(), 1);
        assert!(take_due(&root, &mut schedules, now).unwrap().is_empty());
        let saved = crate::store::read_json::<Value>(&path).unwrap().unwrap();
        assert_eq!(saved[0]["future"], initial[1]["future"]);
        assert_eq!(saved[1]["future"], initial[0]["future"]);
        assert_eq!(saved[1]["ran"], now);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_schedule_due_during_a_crash_runs_once_after_restart_not_twice() {
        let root = std::env::temp_dir().join(format!("ade-m10-schedule-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let hourly = Schedule {
            id: "s".into(),
            name: "Nightly".into(),
            cron: "0 * * * *".into(),
            prompt: "check".into(),
            project: "/p".into(),
            command: Vec::new(),
            precheck: String::new(),
            reuse: false,
            coordinator: false,
            session: String::new(),
            enabled: true,
            created: 0,
            ran: 0,
        };
        save(&root, &[hourly]).unwrap();
        // The app was down from before the first hour until three hours later: three runs were missed.
        let after_restart = 3 * 3_600_000 + 60_000;
        let mut schedules = load(&root).unwrap();
        assert_eq!(take_due(&root, &mut schedules, after_restart).unwrap().len(), 1, "missed runs add up to one");
        // A crash right after the mark: the next start finds it marked and runs nothing.
        let mut reopened = load(&root).unwrap();
        assert_eq!(reopened[0].ran, after_restart);
        assert!(take_due(&root, &mut reopened, after_restart + 1_000).unwrap().is_empty(), "it does not run twice");
        assert!(next_due(&reopened, after_restart).unwrap() > after_restart);
    }
}
