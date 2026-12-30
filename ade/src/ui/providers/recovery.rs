//! What Agent does with a thread that ran into a usage limit (`limit-recovery.tsx`): the two switches of the settings,
//! and the buttons under the banner that says so.

use ade_host::providers::recovery::{limit_recovery_preferences, session_limit_recovery};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};
use serde::Deserialize;

use super::parts::{alert, read, small, status};
use crate::host;
use crate::i18n::tr;
use crate::query;
use crate::ui::kit::button::Variant;
use crate::ui::kit::switch::Switch;
use crate::ui::settings::layout::{Group, Row, Section, Work, follow};

const PREFERENCES: &str = "limit-recovery-preferences";
const RECOVERY: &str = "limit-recovery/";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    snooze_limited_threads: bool,
    auto_resume_limited_threads: bool,
    locked: bool,
}

fn preferences(app: &ade_host::shell::AppHandle, change: Option<(&str, bool)>) -> Result<Preferences, String> {
    read(limit_recovery_preferences(app.state(), app.state(), change.map(|(key, _)| key.into()), change.map(|(_, on)| on))?)
}

pub fn settings(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let held = query::blocking(PREFERENCES, |app| preferences(&app, None), cx);
    follow(&held, window, cx);
    if let Some(error) = held.error(cx) {
        return Some(alert(error.clone()).into_any_element());
    }
    let now = **held.data(cx)?;
    let work = Work::of("limit recovery", window, cx);
    let (busy, error) = (work.read(cx).busy, work.read(cx).error.clone());
    let row = |id: &'static str, key: &'static str, title: &str, words: &str, on: bool, cx: &App| {
        let (title, work) = (tr(title, cx), work.clone());
        let switch = Switch::new("switch", on).name(title.clone()).disabled(now.locked || busy).on_change(move |on, _, cx| {
            let kept = |next: Preferences, cx: &mut App| {
                query::set(PREFERENCES, next, cx);
                query::invalidate(RECOVERY, cx);
            };
            Work::run(&work, |cx| host::blocking(move |app| preferences(&app, Some((key, on))), cx), kept, cx);
        });
        Row::new(title).id(id).managed(now.locked).description(tr(words, cx)).control(switch)
    };
    let snooze =
        row("snooze-limited-threads", "snoozeLimitedThreads", "Snooze until limits reset", "Move limited threads to Snoozed when the agent reports a reset time.", now.snooze_limited_threads, cx);
    let words = "Retry a failed message only if the previous attempt made no changes. Without a reset time, wait 2, 5 and 15 minutes between attempts, then stop.";
    let resume = row("auto-resume-limited-threads", "autoResumeLimitedThreads", "Resume after usage limits", words, now.auto_resume_limited_threads, cx);
    let section =
        Section::new(tr("Usage limits", cx)).description(tr("Applies to local sessions on this device. Scheduled retries end when the app quits.", cx)).child(Group::new().child(snooze).child(resume));
    Some(section.children((!error.is_empty()).then(|| alert(error))).into_any_element())
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    due: i64,
    attempt: u64,
    can_snooze: bool,
    reason: Option<String>,
}

/// "12/27/2026, 3:05:00 PM", as the system's language writes it.
fn moment(at: i64) -> String {
    let at = jiff::Timestamp::from_millisecond(at).unwrap_or_default().to_zoned(jiff::tz::TimeZone::system());
    at.strftime("%-m/%-d/%Y, %-I:%M:%S %p").to_string()
}

/// Whether a retry of the limit at `seq` is scheduled, as far as the app has asked.
pub fn due(id: &str, seq: u64, cx: &mut App) -> bool {
    recovery_of(id, seq, cx).data(cx).is_some_and(|status| status.due > 0)
}

fn recovery_of(id: &str, seq: u64, cx: &mut App) -> query::Held<Status> {
    let asked = id.to_string();
    query::query(
        format!("{RECOVERY}{id}/{seq}"),
        move |app| {
            let asked = asked.clone();
            async move { read(session_limit_recovery(app, asked, seq, "status".into()).await?) }
        },
        cx,
    )
}

/// The ways out of the limit that the session `id` met at `seq`; nothing while a turn runs.
pub fn recovery(id: &str, seq: u64, running: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if running {
        return None;
    }
    let held = recovery_of(id, seq, cx);
    follow(&held, window, cx);
    let Status { due, attempt, can_snooze, reason } = (**held.data(cx)?).clone();
    let work = window.use_keyed_state("recovery", cx, |_, _| Work::default());
    let (busy, error) = (work.read(cx).busy, work.read(cx).error.clone());
    let button = |action: &'static str, label: &str, variant: Variant| {
        let (work, id) = (work.clone(), id.to_string());
        small(action, label.to_string(), variant).disabled(busy).on_click(move |_, _, cx| {
            let of = id.clone();
            let asked = move |cx: &mut App| {
                let answer = host::call(move |app| session_limit_recovery(app, of, seq, action.into()), cx);
                cx.spawn(async move |cx| {
                    let answer = answer.await;
                    // Whatever came of it, the thread may stand elsewhere now.
                    cx.update(|cx| {
                        for key in [RECOVERY, "session-limits", "sidebar-views", "sidebar/", "sessions"] {
                            query::invalidate(key, cx);
                        }
                    });
                    answer
                })
            };
            Work::run(&work, asked, |_, _| {}, cx);
        })
    };
    let free = reason.is_none();
    let says = if due > 0 {
        Some(status(format!("Retry {attempt} of 3 scheduled for {}. Keep the app open.", moment(due))).into_any_element())
    } else {
        reason.map(|reason| div().child(reason).into_any_element())
    };
    let buttons = div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .children(free.then(|| button("resume", "Resume", Variant::Primary)))
        .children((due > 0).then(|| button("cancel", "Cancel auto-resume", Variant::Secondary)))
        .children((due <= 0 && free).then(|| button("schedule", if can_snooze { "Resume at reset" } else { "Retry in 2 minutes" }, Variant::Secondary)))
        .children(can_snooze.then(|| button("snooze", "Snooze until reset", Variant::Secondary)));
    Some(div().mt(px(8.)).flex().flex_col().gap(px(8.)).children(says).child(buttons).children((!error.is_empty()).then(|| alert(error))).into_any_element())
}
