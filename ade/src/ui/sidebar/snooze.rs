//! When a snoozed thread wakes: the presets of its menu, the dialog's own choice, and how a wake reads. From T3 Code's
//! `threadSettled.ts`.

use gpui_kit::App;
use jiff::civil::{Date, Time, Weekday};
use jiff::{SignedDuration, Timestamp, ToSpan as _, Zoned};
use serde::{Deserialize, Serialize};

use crate::i18n;

pub const MAX_PRESETS: usize = 8;
pub const MAX_MINUTES: i64 = 43_200;
/// The wake of a thread that waits for a hand.
pub const INDEFINITE: &str = "9999-12-31T23:59:59.000Z";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Day {
    Today,
    Tomorrow,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

pub const DAYS: [Day; 9] = [Day::Today, Day::Tomorrow, Day::Monday, Day::Tuesday, Day::Wednesday, Day::Thursday, Day::Friday, Day::Saturday, Day::Sunday];

impl Day {
    pub fn name(self) -> &'static str {
        match self {
            Day::Today => "Today",
            Day::Tomorrow => "Tomorrow",
            Day::Monday => "Monday",
            Day::Tuesday => "Tuesday",
            Day::Wednesday => "Wednesday",
            Day::Thursday => "Thursday",
            Day::Friday => "Friday",
            Day::Saturday => "Saturday",
            Day::Sunday => "Sunday",
        }
    }

    /// Its value in a list of choices and in the settings.
    pub fn value(self) -> String {
        self.name().to_lowercase()
    }

    /// How many days after `now` it is; a weekday is never today.
    fn ahead(self, now: &Zoned) -> i64 {
        let weekday = match self {
            Day::Today => return 0,
            Day::Tomorrow => return 1,
            Day::Monday => Weekday::Monday,
            Day::Tuesday => Weekday::Tuesday,
            Day::Wednesday => Weekday::Wednesday,
            Day::Thursday => Weekday::Thursday,
            Day::Friday => Weekday::Friday,
            Day::Saturday => Weekday::Saturday,
            Day::Sunday => Weekday::Sunday,
        };
        match now.weekday().until(weekday) {
            0 => 7,
            days => days.into(),
        }
    }
}

/// An option of the snooze menu, as Settings keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Preset {
    After {
        minutes: i64,
    },
    /// `time` is `18:00`.
    At {
        day: Day,
        time: String,
    },
}

pub fn defaults() -> Vec<Preset> {
    let at = |day, time: &str| Preset::At { day, time: time.into() };
    vec![Preset::After { minutes: 60 }, Preset::After { minutes: 180 }, at(Day::Today, "18:00"), at(Day::Tomorrow, "09:00"), at(Day::Monday, "09:00")]
}

/// An option as the menu has it now.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub id: String,
    pub label: String,
    pub when: String,
    pub until: String,
}

/// What of a moment is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// `6:00 PM`
    Time,
    /// `Thu`
    Weekday,
    /// `Dec 28`, with its year when it is another one.
    Date { year: bool },
}

/// How moments are written: in the window's language and clock, or in English in tests.
pub type Written<'a> = &'a dyn Fn(&Zoned, Shape) -> String;

pub fn written(cx: &App) -> impl Fn(&Zoned, Shape) -> String + '_ {
    |at, shape| match shape {
        Shape::Time => i18n::time_of_day(at.timestamp().as_millisecond() as u64, false, cx),
        Shape::Weekday => i18n::date(at, "EEE", cx),
        Shape::Date { year: false } => i18n::date(at, "MMMd", cx),
        Shape::Date { year: true } => i18n::date(at, "yMMMd", cx),
    }
}

/// A moment as the index keeps it, `2026-12-16T18:00:00.000Z`.
pub fn iso(at: Timestamp) -> String {
    format!("{at:.3}")
}

/// A time as Settings keeps it, `18:00`.
pub fn time(text: &str) -> Option<Time> {
    let (hour, minute) = text.split_once(':')?;
    let part = |text: &str| (text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse::<i8>().ok()).flatten();
    Time::new(part(hour)?, part(minute)?, 0, 0).ok()
}

/// A written time `minutes` later, around midnight.
pub fn later(text: &str, minutes: i64) -> Option<String> {
    Some(time(text)?.wrapping_add(minutes.minutes()).strftime("%H:%M").to_string())
}

fn on(date: Date, at: Time, now: &Zoned) -> Option<Zoned> {
    date.to_datetime(at).to_zoned(now.time_zone().clone()).ok()
}

fn after_label(minutes: i64) -> String {
    let (count, one, many) = match minutes {
        minutes if minutes % 1440 == 0 => (minutes / 1440, "day", "days"),
        minutes if minutes % 60 == 0 => (minutes / 60, "hour", "hours"),
        minutes => (minutes, "minute", "minutes"),
    };
    format!("In {count} {}", if count == 1 { one } else { many })
}

fn at_label(day: Day, at: Time, ahead: i64) -> String {
    match (ahead, day) {
        (0, _) if at.hour() < 12 => "This morning".into(),
        (0, _) if at.hour() < 17 => "This afternoon".into(),
        (0, _) => "This evening".into(),
        (1, _) => "Tomorrow".into(),
        (_, Day::Monday) => "Next week".into(),
        (7, day) => format!("Next {}", day.name()),
        (_, day) => day.name().into(),
    }
}

/// One option's wake, or None for one of today whose time has passed.
pub fn resolve(preset: &Preset, now: &Zoned, written: Written) -> Option<Resolved> {
    let (id, label, wake, names_day) = match preset {
        Preset::After { minutes } => (format!("after:{minutes}"), after_label(*minutes), now.checked_add(SignedDuration::from_mins(*minutes)).ok()?, false),
        Preset::At { day, time: text } => {
            let (at, ahead) = (time(text)?, day.ahead(now));
            let wake = on(now.date().checked_add(ahead.days()).ok()?, at, now)?;
            if wake <= *now {
                return None;
            }
            (format!("at:{}:{text}", day.value()), at_label(*day, at, ahead), wake, !(ahead > 1 && *day == Day::Monday))
        }
    };
    let clock = written(&wake, Shape::Time);
    let when = if names_day || wake.date() == now.date() {
        clock
    } else {
        let week_out = now.date().checked_add(7.days()).ok()?;
        let shape = if wake.date() < week_out { Shape::Weekday } else { Shape::Date { year: wake.year() != now.year() } };
        format!("{} {clock}", written(&wake, shape))
    };
    Some(Resolved { id, label, when, until: iso(wake.timestamp()) })
}

/// The snooze menu: the soonest first, one row for each minute something wakes at, then Indefinitely.
pub fn menu(presets: &[Preset], now: &Zoned, written: Written) -> Vec<Resolved> {
    let mut options: Vec<Resolved> = presets.iter().filter_map(|preset| resolve(preset, now, written)).collect();
    // ISO times in UTC sort as text, and the first 16 characters are the minute.
    options.sort_by(|a, b| a.until[..16].cmp(&b.until[..16]));
    options.dedup_by(|b, a| a.until[..16] == b.until[..16]);
    options.push(Resolved { id: "indefinite".into(), label: "Indefinitely".into(), when: String::new(), until: INDEFINITE.into() });
    options
}

/// Why the options cannot be saved.
pub fn validate(presets: &[Preset]) -> Option<String> {
    if presets.len() > MAX_PRESETS {
        return Some(format!("Up to {MAX_PRESETS} options"));
    }
    presets.iter().zip(1..).find_map(|(preset, number)| match preset {
        Preset::After { minutes } if !(1..=MAX_MINUTES).contains(minutes) => Some(format!("Snooze option {number} must be between 1 minute and 30 days.")),
        Preset::At { time: text, .. } if time(text).is_none() => Some(format!("Choose a valid time for snooze option {number}.")),
        _ => None,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unit {
    Minutes,
    #[default]
    Hours,
    Days,
}

impl Unit {
    pub fn minutes(self) -> i64 {
        match self {
            Unit::Minutes => 1,
            Unit::Hours => 60,
            Unit::Days => 1440,
        }
    }

    /// The largest one that says `minutes` in whole numbers.
    pub fn of(minutes: i64) -> Unit {
        [Unit::Days, Unit::Hours].into_iter().find(|unit| minutes % unit.minutes() == 0).unwrap_or(Unit::Minutes)
    }

    pub fn named(name: &str) -> Unit {
        UNITS.iter().find(|(_, each)| *each == name).map_or_else(Unit::default, |(unit, _)| *unit)
    }

    pub fn name(self) -> &'static str {
        UNITS.iter().find(|(unit, _)| *unit == self).map_or("hours", |(_, name)| *name)
    }
}

/// The option that Settings adds next: the first of these waits that no option has.
pub fn another(presets: &[Preset]) -> Preset {
    let used = |minutes: &i64| presets.iter().any(|preset| matches!(preset, Preset::After { minutes: used } if used == minutes));
    Preset::After { minutes: [30, 60, 120, 180, 240, 480, 1440, 2880].into_iter().find(|minutes| !used(minutes)).unwrap_or(60) }
}

pub const UNITS: [(Unit, &str); 3] = [(Unit::Minutes, "minutes"), (Unit::Hours, "hours"), (Unit::Days, "days")];

/// The Custom snooze dialog's choice.
#[derive(Clone, Debug, PartialEq)]
pub enum Custom {
    /// `2026-12-17` and `08:30`.
    Date {
        date: String,
        time: String,
    },
    Duration {
        amount: f64,
        unit: Unit,
    },
    Indefinite,
}

/// The wake of the dialog's choice, or the error it shows.
pub fn custom_until(choice: &Custom, now: &Zoned) -> Result<String, &'static str> {
    match choice {
        Custom::Indefinite => Ok(INDEFINITE.into()),
        Custom::Duration { amount, unit } => {
            const WRONG: &str = "Enter a positive duration.";
            if !amount.is_finite() || *amount <= 0. {
                return Err(WRONG);
            }
            let wait = SignedDuration::try_from_secs_f64(amount * unit.minutes() as f64 * 60.).map_err(|_| WRONG)?;
            now.timestamp().checked_add(wait).map(iso).map_err(|_| WRONG)
        }
        Custom::Date { date, time: text } => {
            let wake = date.parse::<Date>().ok().zip(time(text)).and_then(|(date, at)| on(date, at, now));
            wake.filter(|wake| wake > now).map(|wake| iso(wake.timestamp())).ok_or("Choose a valid date and time in the future.")
        }
    }
}

/// `Until 6:00 PM`, `Until Thu 9:00 AM`, or `Until woken` for a thread that waits for a hand.
pub fn wake_label(until: Option<&str>, now: &Zoned, written: Written) -> String {
    let wake = until.filter(|until| *until != INDEFINITE).and_then(|until| until.parse::<Timestamp>().ok());
    let Some(wake) = wake.map(|wake| wake.to_zoned(now.time_zone().clone())) else { return "Until woken".into() };
    let clock = written(&wake, Shape::Time);
    if wake.date() == now.date() { format!("Until {clock}") } else { format!("Until {} {clock}", written(&wake, Shape::Weekday)) }
}

/// What each option of the settings list adds to the menu today, or why it adds nothing.
pub fn previews(presets: &[Preset], now: &Zoned, written: Written) -> Vec<Result<Resolved, &'static str>> {
    let mut kept: Vec<Resolved> = Vec::new();
    let preview = |preset: &Preset| {
        let resolved = resolve(preset, now, written).ok_or("Passed for today")?;
        if kept.iter().any(|above| above.id == resolved.id) {
            return Err("Duplicate of an option above");
        }
        if kept.iter().any(|above| above.until == resolved.until) {
            return Err("Same time as an option above");
        }
        kept.push(resolved.clone());
        Ok(resolved)
    };
    presets.iter().map(preview).collect()
}

/// The menu's entries in their order; two with one label are told apart by their times.
pub fn summary(presets: &[Preset], now: &Zoned, written: Written) -> String {
    let menu = menu(presets, now, written);
    let entry = |option: &Resolved| {
        let repeated = menu.iter().filter(|other| other.label == option.label).count() > 1;
        if repeated { format!("{} {}", option.label, option.when) } else { option.label.clone() }
    };
    format!("Menu now: {}", menu.iter().map(entry).collect::<Vec<_>>().join(" · "))
}

#[cfg(test)]
pub mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;

    /// A Wednesday, 10:00.
    pub fn now() -> Zoned {
        at(16, 10)
    }

    fn at(day: i8, hour: i8) -> Zoned {
        date(2026, 12, day).at(hour, 0, 0, 0).to_zoned(TimeZone::fixed(jiff::tz::offset(1))).unwrap()
    }

    pub fn english(at: &Zoned, shape: Shape) -> String {
        at.strftime(match shape {
            Shape::Time => "%-I:%M %p",
            Shape::Weekday => "%a",
            Shape::Date { year: false } => "%b %-d",
            Shape::Date { year: true } => "%b %-d, %Y",
        })
        .to_string()
    }

    fn labels(presets: &[Preset], now: &Zoned) -> Vec<String> {
        menu(presets, now, &english).into_iter().map(|option| option.label).collect()
    }

    fn preset(day: Day, time: &str) -> Preset {
        Preset::At { day, time: time.into() }
    }

    #[test]
    fn the_menu_lists_the_defaults_soonest_first_named_by_the_day_gap() {
        assert_eq!(labels(&defaults(), &now()), ["In 1 hour", "In 3 hours", "This evening", "Tomorrow", "Next week", "Indefinitely"]);
        let options = menu(&defaults(), &now(), &english);
        assert_eq!(options.iter().map(|option| option.when.as_str()).collect::<Vec<_>>(), ["11:00 AM", "1:00 PM", "6:00 PM", "9:00 AM", "Mon 9:00 AM", ""]);
        assert_eq!((options[2].until.as_str(), options[5].until.as_str()), ("2026-12-16T17:00:00.000Z", INDEFINITE));
        let far = resolve(&Preset::After { minutes: 43_200 }, &now(), &english).unwrap();
        assert_eq!((far.label.as_str(), far.when.as_str()), ("In 30 days", "Jan 15, 2027 10:00 AM"));
    }

    #[test]
    fn a_passed_option_of_today_is_left_out_and_two_that_wake_in_one_minute_merge() {
        assert!(!labels(&defaults(), &at(16, 19)).contains(&"This evening".to_string()));
        // On a Sunday tomorrow is Monday.
        assert_eq!(labels(&defaults(), &at(20, 10)), ["In 1 hour", "In 3 hours", "This evening", "Tomorrow", "Indefinitely"]);
        assert_eq!(resolve(&preset(Day::Wednesday, "09:00"), &now(), &english).unwrap().label, "Next Wednesday");
    }

    #[test]
    fn a_ninth_option_a_duration_over_30_days_and_a_malformed_time_are_refused() {
        let nine: Vec<Preset> = (1..=9).map(|index| Preset::After { minutes: index * 10 }).collect();
        assert_eq!(validate(&nine).as_deref(), Some("Up to 8 options"));
        assert!(validate(&[Preset::After { minutes: 43_201 }]).unwrap().contains("30 days"));
        for time in ["25:00", "9:00", "09:60", "0900", "+9:00"] {
            assert!(validate(&[preset(Day::Today, time)]).unwrap().contains("time"), "{time}");
        }
        assert_eq!(validate(&defaults()), None);
    }

    #[test]
    fn a_custom_snooze_is_a_date_a_duration_or_indefinite_and_never_past() {
        let day = |date: &str, time: &str| custom_until(&Custom::Date { date: date.into(), time: time.into() }, &now());
        assert_eq!(day("2026-12-15", "09:00"), Err("Choose a valid date and time in the future."));
        assert_eq!(day("2026-02-30", "09:00"), Err("Choose a valid date and time in the future."));
        assert_eq!(day("2026-12-17", "08:30").as_deref(), Ok("2026-12-17T07:30:00.000Z"));
        let wait = |amount, unit| custom_until(&Custom::Duration { amount, unit }, &now());
        assert_eq!(wait(0., Unit::Hours), Err("Enter a positive duration."));
        assert_eq!(wait(f64::NAN, Unit::Hours), Err("Enter a positive duration."));
        assert_eq!(wait(1e300, Unit::Days), Err("Enter a positive duration."));
        assert_eq!(wait(90., Unit::Minutes).as_deref(), Ok("2026-12-16T10:30:00.000Z"));
        assert_eq!(custom_until(&Custom::Indefinite, &now()).as_deref(), Ok(INDEFINITE));
    }

    #[test]
    fn settings_say_what_each_option_adds_today_or_why_it_adds_nothing() {
        let list = [preset(Day::Today, "18:00"), Preset::After { minutes: 60 }, Preset::After { minutes: 60 }, preset(Day::Today, "20:00"), preset(Day::Tomorrow, "09:00")];
        let said: Vec<String> = previews(&list, &at(16, 19), &english).into_iter().map(|preview| preview.map_or_else(Into::into, |option| option.label)).collect();
        assert_eq!(said, ["Passed for today", "In 1 hour", "Duplicate of an option above", "Same time as an option above", "Tomorrow"]);
        assert_eq!(summary(&defaults(), &now(), &english), "Menu now: In 1 hour · In 3 hours · This evening · Tomorrow · Next week · Indefinitely");
        assert_eq!(summary(&[], &now(), &english), "Menu now: Indefinitely");
        let evenings = [preset(Day::Today, "18:00"), preset(Day::Today, "20:00")];
        assert_eq!(summary(&evenings, &now(), &english), "Menu now: This evening 6:00 PM · This evening 8:00 PM · Indefinitely");
    }

    #[test]
    fn an_option_is_edited_in_its_largest_whole_unit_and_a_new_one_repeats_none() {
        assert_eq!([90, 60, 1440, 1500].map(Unit::of), [Unit::Minutes, Unit::Hours, Unit::Days, Unit::Hours]);
        assert_eq!([another(&[]), another(&[Preset::After { minutes: 30 }, Preset::After { minutes: 60 }])], [30, 120].map(|minutes| Preset::After { minutes }));
        assert_eq!([later("23:59", 1), later("00:00", -1), later("9", 1)], [Some("00:00".into()), Some("23:59".into()), None]);
    }

    #[test]
    fn a_wake_reads_by_its_day() {
        let label = |until| wake_label(until, &now(), &english);
        assert_eq!(label(Some("2026-12-16T17:00:00.000Z")), "Until 6:00 PM");
        assert_eq!(label(Some("2026-12-17T08:00:00.000Z")), "Until Thu 9:00 AM");
        assert_eq!([label(None), label(Some(INDEFINITE)), label(Some("soon"))], ["Until woken"; 3]);
    }
}
