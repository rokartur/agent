//! The usage and context rows of the thread details card: a window's name and what is left of it, and a label, bar and
//! value in one line. Rounding, tones, pace and labels are ported from T3 Code (ThreadDetailsUsage.tsx, usageLimits.ts
//! and contextWindow.ts at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt. As refurnish draws it, ade/web/public/licenses/refurnish-MIT.txt.

use std::rc::Rc;
use std::time::Duration;

use ade_host::usage::UsageLimitWindow;
use gpui_kit::base::{self, Placement};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Hsla, Role, SharedString, Task, Window, black, div, px, relative, white};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::format;
use super::model::{Metric, Pace, Preferences, Runs, resets_in, window_state};
use crate::look::{fade, look, radius, text};
use crate::prefs;
use crate::ui::icons::icon;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible, tabular};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardLimit {
    pub id: String,
    pub label: String,
    pub weekly: bool,
    /// The weekly window of one model, "7d fable", next to the general one.
    pub scoped: bool,
    pub window: UsageLimitWindow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub left: i64,
    pub displayed: i64,
    /// Percent of the window's time still to come; None when the agent gave no reset.
    pub time_left: Option<i64>,
    pub resets_at: Option<i64>,
    pub pace: Option<Pace>,
    pub ahead: bool,
    pub tone: Option<Tone>,
}

/// As `Math.round`: a half goes up.
fn round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

/// A window as the agent names it, "5h", "7d" or "7d fable" for one model's week.
pub fn card_limit(row: &UsageLimitWindow) -> CardLimit {
    let mut words = row.window.split_whitespace();
    let length = words.next().unwrap_or_default();
    let capital = |word: &str| word.chars().take(1).flat_map(char::to_uppercase).chain(word.chars().skip(1)).collect::<String>();
    let scope = words.map(capital).collect::<Vec<_>>().join(" ");
    let known = match length {
        "5h" => "Session",
        "7d" => "Weekly",
        "30d" | "month" => "Monthly",
        _ => &row.window,
    };
    CardLimit {
        id: row.window.clone(),
        label: if scope.is_empty() { known.into() } else { scope.clone() },
        weekly: length == "7d",
        scoped: !scope.is_empty(),
        window: UsageLimitWindow { window: length.into(), used: row.used, resets_at: row.resets_at },
    }
}

/// None once the window has reset: the percent the agent gave is of the week before.
pub fn reading(limit: &CardLimit, now: i64, show_used: bool) -> Option<Reading> {
    let state = window_state(&limit.window, now);
    if state.runs == Runs::Reset {
        return None;
    }
    let left = round(100. - state.used);
    let time_left = state.elapsed.map(|elapsed| round((1. - elapsed) * 100.));
    let ahead = state.pace == Some(Pace::Ahead) && left > 0 && time_left.is_some_and(|time| left < time && time < 100);
    let tone = if left <= 10 {
        Some(Tone::Error)
    } else {
        (left <= 20 || ahead).then_some(Tone::Warning)
    };
    Some(Reading { left, displayed: if show_used { 100 - left } else { left }, time_left, resets_at: state.resets_at, pace: state.pace, ahead, tone })
}

/// "18:30", "tomorrow at 18:30" or "24.12 18:30".
fn upcoming(at: i64, now: i64, zone: &TimeZone, time: &str, tag: &str) -> String {
    let day = |at: i64| Timestamp::from_millisecond(at).unwrap_or_default().to_zoned(zone.clone()).date();
    let (then, today) = (day(at), day(now));
    if then <= today {
        time.into()
    } else if today.tomorrow().is_ok_and(|tomorrow| then == tomorrow) {
        format!("tomorrow at {time}")
    } else {
        let date = if then.year() == today.year() { format::numeric(at, zone, tag) } else { format::date(at, zone, tag) };
        format!("{date} {time}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    pub used: f64,
    pub total: f64,
}

pub fn space_percent(space: Space) -> i64 {
    if space.total > 0. { round((space.used / space.total * 100.).clamp(0., 100.)) } else { 0 }
}

/// Three digits at most: "9.31 GB", "42.1 GB", "926 GB".
pub fn machine_bytes(bytes: f64) -> String {
    let (mut value, mut unit) = (bytes, 0);
    while value >= 1024. && unit < 5 {
        value /= 1024.;
        unit += 1;
    }
    let to = |digits: i32| (value * 10f64.powi(digits)).round() / 10f64.powi(digits);
    let digits = if unit == 0 || to(1) >= 100. {
        0
    } else if to(2) >= 10. {
        1
    } else {
        2
    };
    format!("{value:.digits$} {}", ["B", "KB", "MB", "GB", "TB", "PB"][unit])
}

pub fn now() -> i64 {
    Timestamp::now().as_millisecond()
}

/// Draws its view again each minute, so a countdown moves while the card stays open.
struct Minute(#[allow(dead_code)] Task<()>);

impl Minute {
    fn new(cx: &mut Context<Minute>) -> Minute {
        Minute(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(60)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }))
    }
}

fn hover(cx: &App) -> Hsla {
    if look(cx).dark { fade(white(), 0.08) } else { fade(black(), 0.035) }
}

fn tone_color(tone: Option<Tone>, calm: Hsla, cx: &App) -> Hsla {
    match tone {
        Some(Tone::Error) => look(cx).danger,
        Some(Tone::Warning) => look(cx).warning,
        None => calm,
    }
}

/// The tooltip of a row, at its left: a title over quiet lines.
pub fn row_tooltip(title: String, details: Vec<String>) -> Tooltip {
    let tip = Tooltip::rich(move |_, cx| {
        let look = look(cx);
        div().flex().flex_col().gap(px(2.)).text_color(look.text_muted).child(div().text_color(look.foreground).child(title.clone())).children(details.clone())
    });
    tip.side(Placement::Left).max_w(px(320.)).px(px(8.)).py(px(4.))
}

pub type OpenUsage = Rc<dyn Fn(&mut Window, &mut App)>;

/// One account's limits, a row for each window. `account` names a source other than the agent.
#[derive(IntoElement)]
pub struct LimitRows {
    pub id: SharedString,
    pub account: Option<String>,
    pub limits: Vec<CardLimit>,
    pub open_usage: Option<OpenUsage>,
}

impl RenderOnce for LimitRows {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let minute = window.use_keyed_state(SharedString::from(format!("{} minute", self.id)), cx, |_, cx| Minute::new(cx));
        let _ = minute.read(cx);
        let (now, show_used) = (now(), prefs::get(cx).usage_limits_show_used);
        let mut rows = Vec::new();
        for limit in &self.limits {
            if let Some(reading) = reading(limit, now, show_used) {
                rows.push(limit_row(&self, limit, &reading, now, show_used, window, cx));
            }
        }
        div().flex().flex_col().children(rows)
    }
}

fn limit_row(of: &LimitRows, limit: &CardLimit, reading: &Reading, now: i64, show_used: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let unit = if show_used { "used" } else { "left" };
    let title = format!("{}: {}% {unit}", limit.label, reading.displayed);
    let pace = reading.pace.zip(reading.time_left).map(|(pace, left)| {
        let pace = match pace {
            Pace::Ahead => "Ahead of pace",
            Pace::On => "On pace",
            Pace::Under => "Under pace",
        };
        format!("{pace} · {left}% of the window left")
    });
    let resets = reading.resets_at.map(|at| {
        let time = crate::i18n::time_of_day(at as u64, false, cx);
        format!("Resets {} · {}", resets_in(at, now), upcoming(at, now, &TimeZone::system(), &time, &format::tag(cx)))
    });
    let mut details: Vec<String> = of.account.iter().cloned().chain(pace).chain(resets).collect();
    let name = std::iter::once(title.clone()).chain(details.iter().cloned()).collect::<Vec<_>>().join(". ");
    let open = of.open_usage.clone();
    if open.is_some() {
        details.push("Open usage".into());
    }
    let id = SharedString::from(format!("{} {}", of.id, limit.id));
    let focus = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::LG, 0., -2., cx));
    let (muted, foreground, back) = (look(cx).text_muted, look(cx).foreground, hover(cx));
    let row = text(base::Button::new(id), 500, 13., 19.5)
        .track_focus(&focus)
        .accessibility_label(name)
        .relative()
        .flex()
        .items_center()
        .gap(px(10.))
        .w_full()
        .h(px(32.))
        .px(px(10.))
        .rounded(radius::LG)
        .text_color(fade(foreground, 0.8))
        .hover(move |style| style.bg(back))
        .when_some(open, |row, open| {
            row.cursor_pointer().on_click(move |_, window, cx| {
                Preferences { metric: Metric::Limits, ..Preferences::read(cx) }.save(cx);
                open(window, cx);
            })
        })
        .child(div().text_color(muted).child(icon(if limit.weekly { "calendar" } else { "clock" }, 16.)))
        .child(
            div()
                .flex()
                .items_baseline()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(div().truncate().child(limit.label.clone()))
                .children(of.account.clone().map(|account| text(div(), 400, 12., 16.).truncate().text_color(muted).child(account))),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .gap(px(3.5))
                .font_weight(gpui_kit::FontWeight::NORMAL)
                .font_features(tabular())
                .text_color(muted)
                .child(div().font_weight(gpui_kit::FontWeight::MEDIUM).text_color(tone_color(reading.tone, foreground, cx)).child(format!("{}%", reading.displayed)))
                .child(unit),
        )
        .children(ring);
    row_tooltip(title, details).focus(&focus).on(row).into_any_element()
}

/// One label, bar and value of `usage_rows`.
pub struct UsageRow {
    pub icon: Option<AnyElement>,
    pub label: String,
    pub percent: i64,
    pub value: String,
    pub title: String,
    pub details: Vec<String>,
    /// None takes the one of how full it is.
    pub tone: Option<Option<Tone>>,
}

const WIDEST_LABEL: f32 = 128.;

/// Rows whose labels, bars and values line up: the labels and the values are as wide as their widest.
pub fn usage_rows(id: &'static str, rows: Vec<UsageRow>, window: &mut Window, cx: &mut App) -> AnyElement {
    let font = gpui_kit::Font { features: tabular(), ..window.text_style().font() };
    let style = crate::ui::kit::label::styled(window, font, 500, 13., look(cx).foreground);
    let measure = |text: &str| f32::from(crate::ui::kit::label::width(text.to_string(), 0., &style, window)).ceil();
    let labels = rows.iter().map(|row| (measure(&row.label) + if row.icon.is_some() { 26. } else { 0. }).min(WIDEST_LABEL)).fold(0., f32::max);
    let values = rows.iter().map(|row| measure(&row.value)).fold(0., f32::max);
    let rows = rows.into_iter().enumerate().map(|(at, row)| {
        let tone = row.tone.unwrap_or(match row.percent {
            90.. => Some(Tone::Error),
            80.. => Some(Tone::Warning),
            _ => None,
        });
        let focus = window.use_keyed_state((id, at), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::LG, 0., -2., cx));
        let look = look(cx);
        let (back, calm) = (hover(cx), fade(look.foreground, 0.8));
        let spoken = std::iter::once(&row.title).chain(&row.details).cloned().collect::<Vec<_>>().join(". ");
        let track = div().relative().flex_1().min_w(px(24.)).h(px(3.)).rounded_full().bg(fade(look.text_muted, if look.dark { 0.2 } else { 0.3 }));
        let track = track.when(row.percent > 0, |track| {
            let share = relative((row.percent as f32 / 100.).min(1.));
            track.child(div().absolute().top_0().bottom_0().left_0().min_w(px(6.)).w(share).rounded_full().bg(tone_color(tone, look.text_muted, cx)))
        });
        let element = text(div(), 500, 13., 19.5)
            .id((id, at))
            .track_focus(&focus.clone().tab_stop(true))
            .role(Role::Meter)
            .aria_label(row.label.clone())
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value(row.percent as f64)
            .aria_value(spoken)
            .relative()
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(32.))
            .px(px(10.))
            .rounded(radius::LG)
            .hover(move |style| style.bg(back))
            .child(div().flex().flex_none().items_center().gap(px(10.)).w(px(labels)).text_color(calm).children(row.icon).child(div().min_w_0().truncate().child(row.label)))
            .child(track)
            .child(div().flex_none().w(px(values)).text_right().whitespace_nowrap().font_features(tabular()).text_color(tone_color(tone, calm, cx)).child(row.value))
            .children(ring);
        row_tooltip(row.title, row.details).focus(&focus).on(element)
    });
    let rows: Vec<_> = rows.collect();
    div().flex().flex_col().children(rows).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;
    const NOW: i64 = 1_797_940_800_000;

    fn read(window: &str, used: f64, resets: i64, show_used: bool) -> Option<Reading> {
        reading(&card_limit(&UsageLimitWindow { window: window.into(), used, resets_at: (resets / 1000) as u64 }), NOW, show_used)
    }

    #[test]
    fn windows_read_as_t3_code_names_them() {
        let label = |window: &str| card_limit(&UsageLimitWindow { window: window.into(), used: 0., resets_at: 0 }).label;
        assert_eq!(["5h", "7d", "7d fable", "7d opus 5", "month", "45m"].map(label), ["Session", "Weekly", "Fable", "Opus 5", "Monthly", "45m"]);
    }

    #[test]
    fn a_reading_fills_with_what_is_left_and_warns() {
        let half = NOW + 7 * DAY / 2;
        let calm = read("7d", 3., half, false).unwrap();
        assert_eq!((calm.displayed, calm.time_left, calm.pace, calm.tone), (97, Some(50), Some(Pace::Under), None));
        let used = read("7d", 3., half, true).unwrap();
        assert_eq!((used.displayed, used.left), (3, 97));
        assert_eq!(read("7d fable", 0., NOW + 7 * DAY, false).unwrap().displayed, 100);
        let ahead = read("7d", 70., half, false).unwrap();
        assert_eq!((ahead.ahead, ahead.tone), (true, Some(Tone::Warning)));
        assert_eq!(read("7d", 95., NOW + DAY, false).unwrap().tone, Some(Tone::Error));
        let unknown = read("7d", 3., 0, false).unwrap();
        assert_eq!((unknown.displayed, unknown.time_left, unknown.resets_at), (97, None, None));
        assert_eq!(read("7d", 3., NOW - DAY, false), None);
    }

    #[test]
    fn reset_times_are_short() {
        let said = |at| upcoming(at, NOW, &TimeZone::UTC, "18:30", "en");
        assert_eq!([said(NOW + 1000), said(NOW + DAY), said(NOW + 3 * DAY), said(NOW + 30 * DAY)], ["18:30", "tomorrow at 18:30", "12/25 18:30", "1/21/2027 18:30"]);
    }

    #[test]
    fn memory_and_disk_are_three_digits_and_a_share() {
        let gb = 1024f64.powi(3);
        let sizes = [512., 1536., 9.314 * gb, 9.999 * gb, 42.06 * gb, 99.96 * gb, 926.4 * gb, 1.8 * 1024. * gb].map(machine_bytes);
        assert_eq!(sizes, ["512 B", "1.50 KB", "9.31 GB", "10.0 GB", "42.1 GB", "100 GB", "926 GB", "1.80 TB"]);
        assert_eq!([space_percent(Space { used: 3., total: 8. }), space_percent(Space { used: 0., total: 0. })], [38, 0]);
    }
}
