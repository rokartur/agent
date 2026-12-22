//! The events of an iCalendar file (RFC 5545): the ones that start now, repeating ones included, each in the time zone
//! it names. What cannot be read is counted in the note, never guessed at.

use std::collections::HashMap;

use jiff::ToSpan as _;
use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;

use super::Incoming;
use super::source::News;

/// An event starts its work this long before it begins.
const LEAD: u64 = 60_000;
/// Days, weeks, months or years one rule is followed for: a daily event of 1970 is still found.
const PERIODS: i32 = 40_000;

/// The lines of one component: name, options and value.
struct Fields(Vec<(String, String, String)>);

impl Fields {
    fn read(text: &str) -> Fields {
        Fields(
            text.lines()
                .filter_map(|line| {
                    // A quoted option may hold a colon.
                    let mut quoted = false;
                    let at = line.find(|c| {
                        quoted ^= c == '"';
                        c == ':' && !quoted
                    })?;
                    let (key, value) = (&line[..at], &line[at + 1..]);
                    let (key, options) = key.split_once(';').unwrap_or((key, ""));
                    Some((key.to_uppercase(), options.to_string(), value.trim().to_string()))
                })
                .collect(),
        )
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.0.iter().filter(move |(key, ..)| key == name).map(|(_, options, value)| (options.as_str(), value.as_str()))
    }

    fn one<'a>(&'a self, name: &'a str) -> Option<(&'a str, &'a str)> {
        self.all(name).next()
    }

    fn text(&self, name: &str) -> String {
        let mut text = String::new();
        let mut letters = self.one(name).map_or("", |(_, value)| value).chars();
        while let Some(letter) = letters.next() {
            text.push(match letter {
                '\\' => match letters.next() {
                    Some('n' | 'N') => '\n',
                    Some(letter) => letter,
                    None => break,
                },
                letter => letter,
            });
        }
        text
    }
}

/// The components `name` of a file whose folded lines are joined.
fn blocks<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let (begin, end) = (format!("BEGIN:{name}\n"), format!("END:{name}"));
    text.split(begin.as_str()).skip(1).map(|block| block.split(end.as_str()).next().unwrap_or_default()).collect()
}

/// The time zones the file describes itself, for a name that is no IANA one, such as Outlook's.
type Zones = HashMap<String, TimeZone>;

/// `BYDAY=-1SU;BYMONTH=3` and the hour of its start as the rule of a POSIX time zone.
fn change(part: &Fields) -> Option<String> {
    let rule = Rule::read(part.one("RRULE")?.1)?;
    let (month, (nth, day)) = (rule.months.first()?, rule.days.first()?);
    let week = match nth {
        Some(-1) => 5,
        Some(nth @ 1..=4) => *nth,
        _ => return None,
    };
    let time = moment(part.one("DTSTART")?.1)?.time();
    Some(format!(",M{month}.{week}.{}/{}:{:02}", day.to_sunday_zero_offset(), time.hour(), time.minute()))
}

/// `+0130` as POSIX writes it: the other way round.
fn offset(part: &Fields) -> Option<String> {
    let text = part.one("TZOFFSETTO")?.1;
    let (sign, digits) = (if text.starts_with('-') { "" } else { "-" }, text.trim_start_matches(['+', '-']));
    Some(format!("{sign}{}:{}", digits.get(..2)?, digits.get(2..4)?))
}

fn zones(text: &str) -> Zones {
    let latest = |block: &str, name: &str| blocks(block, name).into_iter().map(Fields::read).max_by_key(|part| part.one("DTSTART").map(|(_, value)| value.to_string()));
    let read = |block: &str| {
        let name = Fields::read(block).one("TZID")?.1.to_string();
        let standard = latest(block, "STANDARD")?;
        let posix = match latest(block, "DAYLIGHT") {
            Some(daylight) if standard.one("RRULE").is_some() => format!("<STD>{}<DST>{}{}{}", offset(&standard)?, offset(&daylight)?, change(&daylight)?, change(&standard)?),
            _ => format!("<STD>{}", offset(&standard)?),
        };
        Some((name, TimeZone::posix(&posix).ok()?))
    };
    blocks(text, "VTIMEZONE").into_iter().filter_map(read).collect()
}

fn moment(value: &str) -> Option<DateTime> {
    DateTime::strptime("%Y%m%dT%H%M%S", value.trim_end_matches('Z')).ok()
}

/// The zone a time is in: its own `Z`, the one it names, or this computer's.
fn zone(options: &str, value: &str, zones: &Zones) -> Option<TimeZone> {
    if value.ends_with('Z') {
        return Some(TimeZone::UTC);
    }
    match options.split(';').find_map(|option| option.strip_prefix("TZID=")).map(|name| name.trim_matches('"')) {
        Some(name) => TimeZone::get(name).ok().or_else(|| zones.get(name).cloned()),
        None => Some(TimeZone::system()),
    }
}

fn stamp(at: DateTime, zone: &TimeZone) -> Option<u64> {
    u64::try_from(at.to_zoned_datetime(zone.clone()).ok()?.timestamp().as_millisecond()).ok()
}

/// Every time a field such as `EXDATE` lists.
fn stamps(event: &Fields, name: &str, zones: &Zones) -> Vec<u64> {
    event.all(name).flat_map(|(options, value)| value.split(',').filter_map(|value| stamp(moment(value)?, &zone(options, value, zones)?))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Every {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Clone, Debug)]
struct Rule {
    every: Every,
    interval: i32,
    count: Option<usize>,
    until: Option<String>,
    /// `2TU`, `-1FR` or just `MO`.
    days: Vec<(Option<i8>, Weekday)>,
    /// Of the month; negative from its end.
    dates: Vec<i8>,
    months: Vec<i8>,
    /// Which of a period's days count; negative from the last.
    picks: Vec<i32>,
    week: Weekday,
}

fn weekday(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

fn numbers<T: std::str::FromStr>(value: &str) -> Option<Vec<T>> {
    value.split(',').map(|part| part.trim().parse().ok()).collect()
}

impl Rule {
    /// None for a rule with a part this does not know: following the rest would start work on the wrong day.
    fn read(text: &str) -> Option<Rule> {
        let mut rule = Rule { every: Every::Day, interval: 1, count: None, until: None, days: vec![], dates: vec![], months: vec![], picks: vec![], week: Weekday::Monday };
        let mut every = None;
        for part in text.split(';').filter(|part| !part.is_empty()) {
            let (key, value) = part.split_once('=')?;
            match key.to_uppercase().as_str() {
                "FREQ" => {
                    every = Some(match value {
                        "DAILY" => Every::Day,
                        "WEEKLY" => Every::Week,
                        "MONTHLY" => Every::Month,
                        "YEARLY" => Every::Year,
                        _ => return None,
                    });
                }
                "INTERVAL" => rule.interval = value.parse().ok().filter(|interval| *interval > 0)?,
                "COUNT" => rule.count = Some(value.parse().ok()?),
                "UNTIL" => rule.until = Some(value.to_string()),
                "BYDAY" => {
                    rule.days = value
                        .split(',')
                        .map(|day| {
                            let (nth, code) = day.trim().split_at_checked(day.trim().len().checked_sub(2)?)?;
                            Some((if nth.is_empty() { None } else { Some(nth.parse().ok()?) }, weekday(code)?))
                        })
                        .collect::<Option<_>>()?;
                }
                "BYMONTHDAY" => rule.dates = numbers(value)?,
                "BYMONTH" => rule.months = numbers(value)?,
                "BYSETPOS" => rule.picks = numbers(value)?,
                "WKST" => rule.week = weekday(value)?,
                _ => return None,
            }
        }
        rule.every = every?;
        let nth = rule.days.iter().any(|(nth, _)| nth.is_some());
        // The fifth Monday of a year or of a week, and dates in a weekly rule, are left to a calendar.
        let odd = match rule.every {
            Every::Day => nth,
            Every::Week => nth || !rule.dates.is_empty(),
            Every::Month => false,
            Every::Year => !rule.days.is_empty() && rule.months.is_empty(),
        };
        (!odd).then_some(rule)
    }

    /// The days of one month the rule names, or the day it began on.
    fn month(&self, first: Date, start: Date) -> Vec<Date> {
        let last = first.last_of_month().day();
        let on = |day: i8| Date::new(first.year(), first.month(), day).ok();
        let day = |date: &i8| on(if *date < 0 { last + 1 + *date } else { *date });
        let fits = |date: &Date| self.days.is_empty() || self.days.iter().any(|(_, day)| *day == date.weekday());
        if !self.dates.is_empty() {
            return self.dates.iter().filter_map(day).filter(fits).collect();
        }
        if self.days.is_empty() {
            return on(start.day()).into_iter().collect();
        }
        self.days
            .iter()
            .flat_map(|(nth, weekday)| match nth {
                Some(nth) => first.nth_weekday_of_month(*nth, *weekday).into_iter().collect(),
                None => (1..=last).filter_map(on).filter(|date| date.weekday() == *weekday).collect::<Vec<_>>(),
            })
            .collect()
    }

    /// The days of the rule's `n`th day, week, month or year. None past the end of time.
    fn period(&self, start: Date, n: i32) -> Option<Vec<Date>> {
        let step = n.checked_mul(self.interval)?;
        let in_month = |date: &Date| self.months.is_empty() || self.months.contains(&date.month());
        let mut days: Vec<Date> = match self.every {
            Every::Day => {
                let date = start.checked_add(step.days()).ok()?;
                let last = date.last_of_month().day();
                let dated = self.dates.is_empty() || self.dates.iter().any(|day| *day == date.day() || last + 1 + *day == date.day());
                let named = self.days.is_empty() || self.days.iter().any(|(_, day)| *day == date.weekday());
                (dated && named).then_some(date).into_iter().collect()
            }
            Every::Week => {
                let week = start.checked_sub(start.weekday().since(self.week).days()).ok()?.checked_add(step.weeks()).ok()?;
                let named: Vec<Weekday> = if self.days.is_empty() { vec![start.weekday()] } else { self.days.iter().map(|(_, day)| *day).collect() };
                named.iter().filter_map(|day| week.checked_add(day.since(self.week).days()).ok()).collect()
            }
            Every::Month => self.month(start.first_of_month().checked_add(step.months()).ok()?, start),
            Every::Year => {
                let year = start.year().checked_add(i16::try_from(step).ok()?)?;
                let months = match (&self.months, &self.dates) {
                    (months, dates) if months.is_empty() && dates.is_empty() => vec![start.month()],
                    (months, _) if months.is_empty() => (1..=12).collect(),
                    (months, _) => months.clone(),
                };
                // The first one fails past the last year there is.
                Date::new(year, 1, 1).ok()?;
                months.iter().filter_map(|month| Date::new(year, *month, 1).ok()).flat_map(|first| self.month(first, start)).collect()
            }
        };
        days.retain(in_month);
        days.sort_unstable();
        days.dedup();
        if !self.picks.is_empty() {
            let count = days.len() as i32;
            let mut picked: Vec<Date> = self.picks.iter().filter_map(|pick| days.get(usize::try_from(if *pick < 0 { count + pick } else { pick - 1 }).ok()?).copied()).collect();
            picked.sort_unstable();
            picked.dedup();
            days = picked;
        }
        Some(days)
    }

    /// The starts after `from` and up to `to`.
    fn between(&self, start: DateTime, zone: &TimeZone, from: u64, to: u64) -> Vec<u64> {
        let last = self.until.as_deref().map_or(Some(u64::MAX), |value| match moment(value) {
            Some(at) => stamp(at, &if value.ends_with('Z') { TimeZone::UTC } else { zone.clone() }),
            // A day: its end.
            None => stamp(Date::strptime("%Y%m%d", value).ok()?.at(23, 59, 59, 0), zone),
        });
        let Some(last) = last else { return Vec::new() };
        let mut left = self.count.unwrap_or(usize::MAX);
        let mut found = Vec::new();
        for n in 0..PERIODS {
            let Some(days) = self.period(start.date(), n) else { break };
            for day in days.into_iter().filter(|day| *day >= start.date()) {
                let Some(at) = stamp(day.to_datetime(start.time()), zone) else { continue };
                if left == 0 || at > last || at > to {
                    return found;
                }
                left -= 1;
                if at > from {
                    found.push(at);
                }
            }
        }
        found
    }
}

/// The events that start between the last look and a minute from now.
pub fn read(text: &str, cursor: &str, now: u64) -> News {
    let until = now + LEAD;
    let from = cursor.parse::<u64>().unwrap_or(until);
    let mut news = News { cursor: until.to_string(), ..News::default() };
    let whole = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let zones = zones(&whole);
    // The alarms inside an event have descriptions of their own.
    let events: Vec<Fields> = blocks(&whole, "VEVENT").into_iter().map(|event| Fields::read(event.split("BEGIN:VALARM").next().unwrap_or_default())).collect();
    // One date of a repeating event that was moved or cancelled is an event of its own beside it.
    let moved: Vec<(String, u64)> = events.iter().flat_map(|event| stamps(event, "RECURRENCE-ID", &zones).into_iter().map(|at| (event.text("UID"), at))).collect();
    let mut unread = 0;
    for event in &events {
        let Some((options, value)) = event.one("DTSTART") else { continue };
        // An event without a time is a whole day, which nothing is due at.
        let Some(at) = moment(value) else { continue };
        if event.text("STATUS") == "CANCELLED" {
            continue;
        }
        let Some(zone) = zone(options, value, &zones) else {
            unread += 1;
            continue;
        };
        let uid = event.text("UID");
        let mut starts = match event.one("RRULE") {
            None => stamp(at, &zone).into_iter().collect(),
            Some((_, rule)) => {
                let Some(rule) = Rule::read(rule) else {
                    unread += 1;
                    continue;
                };
                rule.between(at, &zone, from, until)
            }
        };
        starts.extend(stamps(event, "RDATE", &zones));
        if event.one("RECURRENCE-ID").is_none() {
            let without = stamps(event, "EXDATE", &zones);
            starts.retain(|at| !without.contains(at) && !moved.iter().any(|(of, original)| *of == uid && original == at));
        }
        starts.sort_unstable();
        starts.dedup();
        let organizer = event.one("ORGANIZER").map(|(_, value)| value.to_lowercase().trim_start_matches("mailto:").to_string()).unwrap_or_default();
        for start in starts.into_iter().filter(|at| *at > from && *at <= until) {
            news.messages.push(Incoming {
                id: format!("{uid} {start}"),
                from: organizer.clone(),
                title: event.text("SUMMARY"),
                text: event.text("DESCRIPTION"),
                cursor: start.to_string(),
                thread: String::new(),
            });
        }
    }
    news.messages.sort_by_key(|message| message.cursor.parse::<u64>().unwrap_or(0));
    if unread > 0 {
        news.note = format!(" Left out: {unread} events whose repeat rule or time zone cannot be read. Make those a schedule in the Calendar here.");
    }
    news
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(time: &str) -> u64 {
        stamp(moment(time).unwrap(), &TimeZone::UTC).unwrap()
    }

    /// The starts of an event of these lines in a year from its start, in UTC.
    fn starts(event: &str) -> Vec<String> {
        let file = format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:1\n{event}\nEND:VEVENT\nEND:VCALENDAR");
        let first = utc("20260101T000000Z");
        let news = read(&file, &first.to_string(), utc("20270101T000000Z"));
        news.messages.iter().map(|message| jiff::Timestamp::from_millisecond(message.cursor.parse().unwrap()).unwrap().strftime("%m-%dT%H").to_string()).collect()
    }

    #[test]
    fn a_calendar_gives_each_event_once_and_names_what_it_leaves_out() {
        let file = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART;TZID=Europe/Warsaw:20260601T100000\r\nSUMMARY:Report\\, weekly\r\nDESCRIPTION:Write\r\n  it\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:2\r\nRRULE:FREQ=HOURLY\r\nDTSTART:20260601T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:3\r\nDTSTART;VALUE=DATE:20260601\r\nEND:VEVENT\r\nEND:VCALENDAR";
        let start = utc("20260601T080000Z");
        let first = read(file, "", start - 3_600_000);
        assert!(first.messages.is_empty(), "the first look only marks the place");
        let due = read(file, &first.cursor, start);
        assert_eq!((due.messages.len(), due.messages[0].title.as_str(), due.messages[0].text.as_str()), (1, "Report, weekly", "Write it"));
        assert!(due.note.contains("Left out: 1 "));
        assert!(read(file, &due.cursor, start + 60_000).messages.is_empty());
    }

    #[test]
    fn a_repeating_event_keeps_its_hour_over_the_change_of_time() {
        let weekly = starts("DTSTART;TZID=Europe/Warsaw:20260316T100000\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20260402T000000Z");
        assert_eq!(weekly, ["03-16T09", "03-18T09", "03-23T09", "03-25T09", "03-30T08", "04-01T08"]);
        assert_eq!(starts("DTSTART:20260105T080000Z\nRRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=3"), ["01-05T08", "01-19T08", "02-02T08"]);
        assert_eq!(starts("DTSTART:20260105T080000Z\nRRULE:FREQ=DAILY;UNTIL=20260107"), ["01-05T08", "01-06T08", "01-07T08"]);
    }

    #[test]
    fn a_rule_of_months_and_years_finds_its_days() {
        assert_eq!(starts("DTSTART:20260131T080000Z\nRRULE:FREQ=MONTHLY;COUNT=3"), ["01-31T08", "03-31T08", "05-31T08"], "a month without a 31st has none");
        assert_eq!(starts("DTSTART:20260113T080000Z\nRRULE:FREQ=MONTHLY;BYDAY=2TU;COUNT=2"), ["01-13T08", "02-10T08"]);
        assert_eq!(starts("DTSTART:20260130T080000Z\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=2"), ["01-30T08", "02-27T08"], "the last working day");
        assert_eq!(starts("DTSTART:20260131T080000Z\nRRULE:FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=2"), ["01-31T08", "02-28T08"]);
        assert_eq!(starts("DTSTART:20260301T080000Z\nRRULE:FREQ=YEARLY"), ["03-01T08"]);
        assert_eq!(starts("DTSTART:20260301T080000Z\nRRULE:FREQ=YEARLY;BYMONTH=3,10;BYDAY=-1SU"), ["03-29T08", "10-25T08"]);
        for strange in ["FREQ=YEARLY;BYDAY=20MO", "FREQ=DAILY;BYHOUR=9,10", "FREQ=WEEKLY;BYWEEKNO=2", "INTERVAL=2", "FREQ=DAILY;INTERVAL=0"] {
            assert!(Rule::read(strange).is_none(), "{strange}");
        }
    }

    #[test]
    fn a_date_that_was_moved_or_taken_out_does_not_start_twice() {
        let file = "BEGIN:VEVENT\nUID:1\nDTSTART:20260105T080000Z\nRRULE:FREQ=DAILY;COUNT=5\nEXDATE:20260106T080000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:1\nRECURRENCE-ID:20260107T080000Z\nDTSTART:20260107T120000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:1\nRECURRENCE-ID:20260108T080000Z\nDTSTART:20260108T080000Z\nSTATUS:CANCELLED\nEND:VEVENT\n";
        let news = read(file, &utc("20260101T000000Z").to_string(), utc("20270101T000000Z"));
        let starts: Vec<u64> = news.messages.iter().map(|message| message.cursor.parse().unwrap()).collect();
        assert_eq!(starts, ["20260105T080000Z", "20260107T120000Z", "20260109T080000Z"].map(utc));
    }

    #[test]
    fn a_zone_only_the_file_knows_is_read_from_it() {
        let zone = "BEGIN:VTIMEZONE\nTZID:Office\nBEGIN:STANDARD\nDTSTART:16010101T030000\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010101T020000\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\n";
        let event = "BEGIN:VEVENT\nUID:1\nDTSTART;TZID=Office:20260328T100000\nRRULE:FREQ=DAILY;COUNT=2\nEND:VEVENT\n";
        let read = |file: &str| read(file, &utc("20260101T000000Z").to_string(), utc("20270101T000000Z"));
        let news = read(&format!("{zone}{event}"));
        let starts: Vec<u64> = news.messages.iter().map(|message| message.cursor.parse().unwrap()).collect();
        assert_eq!(starts, ["20260328T090000Z", "20260329T080000Z"].map(utc));
        assert!(read(event).note.contains("Left out: 1 "), "an unknown zone is named, not guessed");
    }
}
