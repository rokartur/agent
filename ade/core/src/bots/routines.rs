//! The routines an import brings: what each says about itself, whether this app can run it, and when it would run.
//! What a source does not state is listed as not stated; it is never filled in from a guess.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::log::redact;
use crate::wake::{Cron, Zone};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// `Routine::schedule` is five cron fields, read in `Routine::time_zone`.
    Cron,
    /// Every `Routine::schedule` minutes.
    Interval,
    /// Once, at the ISO 8601 time in `Routine::schedule`.
    Once,
    /// When something outside happens; `Routine::schedule` says what.
    Event,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Restored,
    #[default]
    NeedsInput,
    Unsupported,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub when: When,
    pub schedule: String,
    /// An IANA name; empty when the source names none.
    pub time_zone: String,
    pub conditions: String,
    /// What to do, in order.
    pub steps: String,
    pub performers: Vec<String>,
    pub tools: Vec<String>,
    pub recipients: Vec<String>,
    /// The form of the result.
    pub output: String,
    pub approvals: String,
    pub on_error: String,
    /// Whether it ran in the source.
    pub enabled: bool,
    /// The conversation it was found in; empty for one from the source's setup.
    pub conversation: String,
    /// The ids of the messages it was found in.
    pub sources: Vec<String>,
    pub status: Status,
    /// Why it has this status, and what the source does not state.
    pub why: Vec<String>,
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().trim().to_string()
}

/// An automation as Grok Bot lists it: `CRON_TZ=Europe/Warsaw 0 8 * * *` under `trigger.schedule`.
pub fn configured(value: &Value) -> Routine {
    let trigger = &value["trigger"];
    let mut schedule = [text(trigger, "schedule"), text(value, "schedule")].into_iter().find(|text| !text.is_empty()).unwrap_or_default();
    let mut zone = [text(trigger, "timeZone"), text(value, "timeZone"), text(value, "time_zone")].into_iter().find(|text| !text.is_empty()).unwrap_or_default();
    if let Some((named, rest)) = schedule.strip_prefix("CRON_TZ=").or_else(|| schedule.strip_prefix("TZ=")).and_then(|rest| rest.split_once(' ')) {
        (zone, schedule) = (named.to_string(), rest.trim().to_string());
    }
    let when = match text(trigger, "type").to_lowercase().as_str() {
        "cron" | "schedule" | "" if Cron::parse(&schedule).is_ok() => When::Cron,
        "interval" => When::Interval,
        "once" | "one_time" | "at" => When::Once,
        "" => When::Unknown,
        "cron" | "schedule" => When::Cron,
        kind => {
            schedule = [kind.to_string(), text(trigger, "description"), text(value, "triggerDescription")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(": ");
            When::Event
        }
    };
    if when == When::Once && schedule.is_empty() {
        schedule = [text(trigger, "firesAt"), text(trigger, "at")].into_iter().find(|text| !text.is_empty()).unwrap_or_default();
    }
    let targets = value["delivery"]["targets"].as_array().into_iter().flatten();
    let mut routine = Routine {
        id: [text(value, "automationId"), text(value, "id")].into_iter().find(|text| !text.is_empty()).unwrap_or_default(),
        name: redact(&text(value, "name")),
        when,
        schedule,
        time_zone: zone,
        steps: redact(&[text(value, "prompt"), text(value, "instructions")].into_iter().find(|text| !text.is_empty()).unwrap_or_default()),
        recipients: targets.map(|target| redact(&target.as_str().map_or_else(|| text(target, "name"), String::from))).filter(|name| !name.is_empty()).collect(),
        enabled: value["isEnabled"].as_bool().or_else(|| value["enabled"].as_bool()).unwrap_or(false),
        ..Routine::default()
    };
    let window = &trigger["window"];
    if text(trigger, "timing") == "flexible"
        && let (Some(early), Some(late)) = (window["earlyMinutes"].as_u64(), window["lateMinutes"].as_u64())
    {
        routine.conditions = format!("Grok Bot could start it {early} minutes early to {late} minutes late. Here it starts on time.");
    }
    routine.judge();
    routine
}

/// The longest interval that is read as one: ten years, in minutes.
const MAX_INTERVAL: u64 = 10 * 366 * 24 * 60;

/// Whether a target is the conversation itself, which every routine here reports to.
fn own_chat(target: &str) -> bool {
    let target = target.to_lowercase();
    ["chat", "bot", "conversation", "thread", "self", "user", "inbox", "me"].iter().any(|word| target == *word)
}

impl Routine {
    pub fn cron(&self) -> Result<Cron, String> {
        Cron::parse(&self.schedule)
    }

    /// The milliseconds between two runs of an interval.
    pub fn every(&self) -> Option<u64> {
        self.schedule.trim().parse::<u64>().ok().filter(|minutes| (1..=MAX_INTERVAL).contains(minutes)).map(|minutes| minutes * 60_000)
    }

    /// A time with an offset is one moment, whatever the zone.
    fn moment(&self) -> Option<jiff::Timestamp> {
        self.schedule.parse().ok()
    }

    fn once(&self) -> Option<u64> {
        if let Some(at) = self.moment() {
            return u64::try_from(at.as_millisecond()).ok();
        }
        let zone = jiff::tz::TimeZone::get(&self.time_zone).ok()?;
        let at = self.schedule.parse::<jiff::civil::DateTime>().ok()?.to_zoned_datetime(zone).ok()?;
        u64::try_from(at.timestamp().as_millisecond()).ok()
    }

    /// Sets the status and its reasons.
    pub fn judge(&mut self) {
        let mut needs = Vec::new();
        let mut never = Vec::new();
        match self.when {
            When::Cron => {
                if let Err(error) = self.cron() {
                    needs.push(format!("Its schedule does not read: {error}."));
                }
            }
            When::Interval if self.every().is_some() => {}
            When::Interval => needs.push("Say how many minutes apart it runs.".into()),
            When::Once if self.once().is_some() => {}
            When::Once => needs.push("Say the day and the time it runs at.".into()),
            When::Event => {
                let event = self.schedule.to_lowercase();
                let known = ["slack", "teams", "mail", "calendar", "meeting"].into_iter().find(|kind| event.contains(kind));
                match known {
                    Some(kind) => needs.push(format!("It starts on {kind}, which Agent does not read. Give it a time, or a webhook the other side calls.")),
                    None if ["webhook", "github", "gitlab", "http", "linear", "jira"].iter().any(|kind| event.contains(kind)) => {
                        needs.push("It starts on an outside event. It gets a webhook address here, which the sender must be given.".into())
                    }
                    None => never.push(format!("Nothing here can tell when \"{}\" happens.", self.schedule)),
                }
            }
            When::Unknown => needs.push("The source does not say when it runs.".into()),
        }
        if self.when == When::Cron || (self.when == When::Once && self.moment().is_none()) {
            match Zone::named(&self.time_zone) {
                Ok(_) => {}
                Err(_) if self.time_zone.is_empty() => needs.push("The source names no time zone. Choose one.".into()),
                Err(error) => needs.push(error),
            }
        }
        if self.steps.trim().is_empty() {
            needs.push("The source does not say what it does.".into());
        }
        for target in self.recipients.iter().filter(|target| !own_chat(target)) {
            needs.push(format!("It reported to {target}, which Agent cannot write to. Change where it reports."));
        }
        self.status = if !never.is_empty() {
            Status::Unsupported
        } else if !needs.is_empty() {
            Status::NeedsInput
        } else {
            Status::Restored
        };
        let unstated: Vec<&str> = [
            ("who does it", self.performers.is_empty()),
            ("the form of the result", self.output.is_empty()),
            ("approvals", self.approvals.is_empty()),
            ("what to do on an error", self.on_error.is_empty()),
        ]
        .into_iter()
        .filter_map(|(name, missing)| missing.then_some(name))
        .collect();
        self.why = never.into_iter().chain(needs).collect();
        if !unstated.is_empty() {
            self.why.push(format!("The source does not state {}.", unstated.join(", ")));
        }
    }

    /// The next `count` times it would run after `from`, in milliseconds. It sends and starts nothing.
    pub fn simulate(&self, from: u64, count: usize) -> Vec<u64> {
        match self.when {
            When::Cron => {
                let (Ok(cron), Ok(zone)) = (self.cron(), Zone::named(&self.time_zone)) else { return Vec::new() };
                let mut times = Vec::new();
                while times.len() < count
                    && let Some(next) = cron.next_in(times.last().copied().unwrap_or(from), &zone)
                {
                    times.push(next);
                }
                times
            }
            When::Interval => self.every().map(|every| (1..=count as u64).map(|n| from + n * every).collect()).unwrap_or_default(),
            When::Once => self.once().filter(|at| *at > from).into_iter().collect(),
            When::Event | When::Unknown => Vec::new(),
        }
    }

    /// The prompt a run starts with.
    pub fn prompt(&self) -> String {
        let mut text = self.steps.trim().to_string();
        for (name, value) in [("Conditions", &self.conditions), ("Form of the result", &self.output), ("Approvals", &self.approvals), ("On an error", &self.on_error)] {
            if !value.trim().is_empty() {
                text.push_str(&format!("\n\n{name}: {}", value.trim()));
            }
        }
        for (name, list) in [("Done by", &self.performers), ("Tools", &self.tools), ("Report to", &self.recipients)] {
            if !list.is_empty() {
                text.push_str(&format!("\n\n{name}: {}", list.join(", ")));
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 2026-06-01 00:00 UTC, a Monday.
    const MONDAY: u64 = 1_780_272_000_000;

    #[test]
    fn a_grok_bot_schedule_keeps_its_zone_and_names_what_is_not_stated() {
        let routine = configured(&json!({"id": "a", "name": "Digest", "prompt": "Write it", "isEnabled": true,
            "trigger": {"type": "cron", "schedule": "CRON_TZ=Europe/Warsaw 0 8 * * 1-5", "timing": "flexible", "window": {"earlyMinutes": 15, "lateMinutes": 15}}, "delivery": {"targets": ["chat"]}}));
        assert_eq!((routine.when, routine.schedule.as_str(), routine.time_zone.as_str(), routine.status), (When::Cron, "0 8 * * 1-5", "Europe/Warsaw", Status::Restored));
        assert!(routine.why[0].contains("does not state who does it") && routine.conditions.contains("15 minutes early"));
        assert_eq!(routine.simulate(MONDAY, 2), [MONDAY + 6 * 3_600_000, MONDAY + 30 * 3_600_000], "08:00 in Warsaw is 06:00 UTC in June");
    }

    #[test]
    fn a_time_with_an_offset_needs_no_zone_and_an_endless_interval_is_refused() {
        let mut routine = Routine { when: When::Once, schedule: "2027-01-01T09:00:00+01:00".into(), steps: "x".into(), ..Routine::default() };
        routine.judge();
        assert_eq!(routine.status, Status::Restored, "{:?}", routine.why);
        routine.schedule = "2027-01-01T09:00:00".into();
        routine.judge();
        assert_eq!(routine.status, Status::NeedsInput);
        routine = Routine { when: When::Interval, schedule: "307445734561826".into(), steps: "x".into(), ..Routine::default() };
        routine.judge();
        assert!(routine.status == Status::NeedsInput && routine.simulate(MONDAY, 3).is_empty());
        routine.schedule = "90".into();
        assert_eq!(routine.simulate(MONDAY, 2), [MONDAY + 5_400_000, MONDAY + 10_800_000]);
    }

    #[test]
    fn an_unknown_zone_a_channel_outside_and_an_unknown_event_are_told_apart() {
        let mut routine = Routine { when: When::Cron, schedule: "0 9 * * *".into(), steps: "x".into(), ..Routine::default() };
        routine.judge();
        assert!(routine.status == Status::NeedsInput && routine.why[0].contains("no time zone"));
        assert!(routine.simulate(MONDAY, 3).is_empty(), "no zone, no times");
        routine.time_zone = "UTC".into();
        routine.recipients = vec!["Slack #team".into()];
        routine.judge();
        assert!(routine.status == Status::NeedsInput && routine.why[0].contains("Slack #team"));
        routine.recipients.clear();
        routine.judge();
        assert_eq!(routine.status, Status::Restored);
        let mut strange = configured(&json!({"name": "s", "prompt": "x", "trigger": {"type": "doorbell"}}));
        assert_eq!(strange.status, Status::Unsupported);
        strange.schedule = "github: push".into();
        strange.judge();
        assert_eq!(strange.status, Status::NeedsInput);
    }
}
