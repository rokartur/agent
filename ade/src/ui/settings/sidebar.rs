//! The rows of the sidebar's preferences (`sidebar-settings.tsx`): its links, confirmations, Working section, auto-settle
//! and snooze options, and what of it is in Labs. The preferences themselves are the sidebar's (`ui::sidebar::prefs`).

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Entity, Subscription, Window, div, px};
use jiff::Zoned;

use super::layout::{Row, Save, described, glyph_button, native_select, number_field, ruled, text_button};
use crate::look::{look, radius};
use crate::ui::kit::date_field::{DateEvent, DateState, Kind};
use crate::ui::kit::markdown::prose;
use crate::ui::kit::select::Choice;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::sidebar::dialogs::date_field;
use crate::ui::sidebar::prefs::{self, Prefs, key};
use crate::ui::sidebar::snooze::{self, Day, Preset};

/// The preferences the settings edit, as "Restore device defaults" names them, and whether two documents agree on one.
type Restored = (&'static str, &'static str, fn(&Prefs, &Prefs) -> bool);

const RESTORED: [Restored; 13] = [
    (key::HIDDEN_NAVIGATION, "Navigation entries", |a, b| a.hidden_navigation == b.hidden_navigation),
    (key::CONFIRM_UNPIN, "Unpin confirmation", |a, b| a.confirm_unpin == b.confirm_unpin),
    (key::CONFIRM_ARCHIVE, "Archive confirmation", |a, b| a.confirm_archive == b.confirm_archive),
    (key::CONFIRM_DELETE, "Delete confirmation", |a, b| a.confirm_delete == b.confirm_delete),
    (key::WORKING_SHELF, "Working section", |a, b| a.working_shelf == b.working_shelf),
    (key::AUTO_SETTLE_DAYS, "Auto-settle inactive threads", |a, b| a.auto_settle_days == b.auto_settle_days),
    (key::AUTO_SETTLE_KEEP_PULL_REQUESTS, "Keep threads with a PR", |a, b| a.auto_settle_keep_pull_requests == b.auto_settle_keep_pull_requests),
    (key::AUTO_SETTLE_ON_MERGE, "Auto-settle merged threads", |a, b| a.auto_settle_on_merge == b.auto_settle_on_merge),
    (key::SNOOZE_PRESETS, "Snooze options", |a, b| a.snooze_presets == b.snooze_presets),
    (key::BORING, "Boring sidebar (group by project)", |a, b| a.boring == b.boring),
    (key::MULTILINE, "Two-line folder rows", |a, b| a.multiline == b.multiline),
    (key::GROUPS_ENABLED, "Thread groups", |a, b| a.groups_enabled == b.groups_enabled),
    (key::GROUP_TINT, "Group color background", |a, b| a.group_tint == b.group_tint),
];

/// The names of the sidebar's preferences that differ from their defaults.
pub(super) fn changed(cx: &mut App) -> Vec<&'static str> {
    let (now, defaults) = (prefs::prefs(cx), Prefs::default());
    RESTORED.iter().filter(|(_, _, same)| !same(&now, &defaults)).map(|(_, name, _)| *name).collect()
}

pub(super) fn restore(cx: &mut App) {
    let (now, defaults) = (prefs::prefs(cx), Prefs::default());
    let written = serde_json::json!({
        key::HIDDEN_NAVIGATION: defaults.hidden_navigation, key::CONFIRM_UNPIN: defaults.confirm_unpin, key::CONFIRM_ARCHIVE: defaults.confirm_archive,
        key::CONFIRM_DELETE: defaults.confirm_delete, key::WORKING_SHELF: defaults.working_shelf, key::AUTO_SETTLE_DAYS: defaults.auto_settle_days,
        key::AUTO_SETTLE_KEEP_PULL_REQUESTS: defaults.auto_settle_keep_pull_requests, key::AUTO_SETTLE_ON_MERGE: defaults.auto_settle_on_merge,
        key::SNOOZE_PRESETS: defaults.snooze_presets, key::BORING: defaults.boring, key::MULTILINE: defaults.multiline,
        key::GROUPS_ENABLED: defaults.groups_enabled, key::GROUP_TINT: defaults.group_tint,
    });
    let changes: Vec<_> = RESTORED.iter().filter(|(_, _, same)| !same(&now, &defaults)).map(|(key, ..)| (*key, written[*key].clone())).collect();
    prefs::set_all(changes, cx).detach();
}

fn switch(title: &'static str, description: &'static str, on: bool, change: impl Fn(bool, &mut App) + 'static) -> AnyElement {
    let switch = Switch::new("switch", on).name(title).on_change(move |on, _, cx| change(on, cx));
    div().id(title).child(Row::new(title).beside().description(description).control(switch)).into_any_element()
}

fn flag(key: &'static str, title: &'static str, description: &'static str, on: bool) -> AnyElement {
    switch(title, description, on, move |on, cx| prefs::set(key, on, cx))
}

/// The rows of the sidebar's own settings one under the other: besides the group's hairline over each but the first they
/// keep the faint line the sidebar's file draws under each but the last.
pub(super) fn listed(rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let rows: Vec<_> = rows.into_iter().collect();
    let (last, faint) = (rows.len().saturating_sub(1), look(cx).border_subtle);
    let row = |(at, row): (usize, AnyElement)| div().when(at < last, |line| line.border_b_1().border_color(faint)).child(row).into_any_element();
    ruled(rows.into_iter().enumerate().map(row), cx)
}

/// Settings → General → Confirmations.
pub(super) fn confirmations(cx: &mut App) -> Vec<AnyElement> {
    let prefs = prefs::prefs(cx);
    vec![
        flag(key::CONFIRM_UNPIN, "Unpin confirmation", "Ask before a thread leaves the pinned section.", prefs.confirm_unpin),
        flag(key::CONFIRM_ARCHIVE, "Archive confirmation", "Ask before archiving a thread.", prefs.confirm_archive),
        flag(key::CONFIRM_DELETE, "Delete confirmation", "Ask before deleting a thread and its history.", prefs.confirm_delete),
    ]
}

/// Settings → Labs: folders by project, and thread groups.
pub(super) fn labs(cx: &mut App) -> Vec<AnyElement> {
    let prefs = prefs::prefs(cx);
    let boring = "Group sidebar threads into project folders. Pinned threads stay on top, and Snoozed and Settled stay below the folders.";
    let groups = "In the sidebar, choose Add to group… or Move to group… (under Organize if shown). Forks and agent-started threads join automatically. Subagents stay separate.";
    let mut rows = vec![flag(key::BORING, "Boring sidebar (group by project)", boring, prefs.boring)];
    if prefs.boring {
        rows.push(flag(key::MULTILINE, "Two-line folder rows", "Show folder threads on two lines: the title, then the machine and the agent.", prefs.multiline));
    }
    rows.push(flag(key::GROUPS_ENABLED, "Thread groups", groups, prefs.groups_enabled));
    if prefs.groups_enabled {
        rows.push(flag(key::GROUP_TINT, "Group color background", "Tint a thread group and its threads with the group's icon color.", prefs.group_tint));
    }
    rows
}

/// Settings → Threads: the Working section, auto-settle and the snooze options.
pub(super) fn threads(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let prefs = prefs::prefs(cx);
    let working = "Fold working and monitoring threads into a Working section. They return to the top of the inbox when they need you. The boring sidebar in Labs has no Working section.";
    let mut rows = vec![
        flag(key::PULL_REQUEST_CARDS, "Pull request cards", "Show the watched pull request, branch and pending checks below the thread title.", prefs.pull_request_cards),
        flag(key::WORKING_SHELF, "Working section", working, prefs.working_shelf),
        switch("Auto-settle inactive threads", "Any new activity un-settles a thread automatically.", prefs.auto_settle_days.is_some(), |on, cx| {
            prefs::set(key::AUTO_SETTLE_DAYS, on.then_some(7), cx);
        }),
    ];
    if let Some(days) = prefs.auto_settle_days {
        let title = "Days of inactivity before auto-settle";
        let field = number_field("auto-settle days", title.into(), days.into(), 1..=90, |days, _, cx| prefs::set(key::AUTO_SETTLE_DAYS, days, cx), window, cx);
        rows.push(Row::new(title).beside().description("Sidebar threads with no activity for this long settle automatically.").control(field).into_any_element());
    }
    let keep = "Inactivity does not settle threads with a pull request. Merge and close still do.";
    rows.push(flag(key::AUTO_SETTLE_KEEP_PULL_REQUESTS, "Keep threads with a PR", keep, prefs.auto_settle_keep_pull_requests));
    rows.push(flag(key::AUTO_SETTLE_ON_MERGE, "Auto-settle merged threads", "Settle a thread when its pull request merges or closes.", prefs.auto_settle_on_merge));
    let reset = (prefs.snooze_presets != snooze::defaults()).then(|| {
        let label = "Reset snooze options to default";
        let button = glyph_button("reset snooze", "undo-2", 14., label, window, cx).on_click(|_, _, cx| prefs::set(key::SNOOZE_PRESETS, snooze::defaults(), cx));
        Tooltip::text(label).on(button)
    });
    let row = Row::new("Snooze options").beside().description("Choices in every snooze menu, listed soonest first. Weekdays mean the next one after today.");
    let row = match reset {
        Some(reset) => row.control(reset),
        None => row,
    };
    rows.push(row.child(presets(&prefs.snooze_presets, window, cx)).into_any_element());
    rows
}

/// The unit a wait is written in: the largest that leaves it whole.
fn unit(minutes: i64) -> (&'static str, i64) {
    match minutes {
        minutes if minutes % 1440 == 0 => ("days", 1440),
        minutes if minutes % 60 == 0 => ("hours", 60),
        _ => ("minutes", 1),
    }
}

const LONGEST: i64 = 43_200;

/// The option a click on Add brings: the first usual wait the list does not have.
fn next(presets: &[Preset]) -> Preset {
    let minutes = [30, 60, 120, 180, 240, 480, 1440, 2880].into_iter().find(|minutes| !presets.contains(&Preset::After { minutes: *minutes })).unwrap_or(60);
    Preset::After { minutes }
}

fn presets(presets: &[Preset], window: &mut Window, cx: &mut App) -> AnyElement {
    let now = Zoned::now();
    let (previews, summary) = {
        let written = snooze::written(cx);
        (snooze::previews(presets, &now, &written), snooze::summary(presets, &now, &written))
    };
    let save = |presets: Vec<Preset>, cx: &mut App| prefs::set(key::SNOOZE_PRESETS, presets, cx);
    let (muted, strong) = (look(cx).text_muted, look(cx).foreground);
    let all: Rc<Vec<Preset>> = Rc::new(presets.to_vec());
    let rows: Vec<_> = presets
        .iter()
        .zip(previews)
        .enumerate()
        .map(|(index, (preset, preview))| {
            let change = {
                let all = all.clone();
                Rc::new(move |preset: Preset, cx: &mut App| {
                    let mut next = all.to_vec();
                    next[index] = preset;
                    save(next, cx);
                })
            };
            let part = |words: String, color| prose(words, 12., 16., color);
            let shown = div().flex().min_w_0().flex_1().gap(px(8.));
            let shown = match preview {
                Ok(option) => shown.child(part(option.label.to_string(), strong)).child(part(option.when.to_string(), muted)),
                Err(why) => shown.child(part(why.to_string(), muted)),
            };
            let all = all.clone();
            let remove = glyph_button("remove", "x", 14., format!("Remove snooze option {}", index + 1), window, cx).on_click(move |_, _, cx| {
                let mut next = all.to_vec();
                next.remove(index);
                save(next, cx);
            });
            let fields = window.with_id(("preset fields", index), |window| fields(preset, change, window, cx));
            div()
                .id(("preset", index))
                .role(gpui_kit::Role::Group)
                .aria_label(format!("Snooze option {}", index + 1))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(div().flex_grow(1.).child(fields))
                .child(shown)
                .child(remove)
        })
        .collect();
    let full = presets.len() >= snooze::MAX_PRESETS;
    let add = text_button("add option", "plus", "Add option", full, window, cx).h(px(24.)).px(px(6.)).on_click(move |_, _, cx| {
        let mut list = all.to_vec();
        list.push(next(&all));
        save(list, cx);
    });
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .pt(px(8.))
        .children(rows)
        .child(described(summary, cx))
        .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(add).children(full.then(|| described(format!("Up to {} options", snooze::MAX_PRESETS), cx))))
        .into_any_element()
}

fn fields(preset: &Preset, change: Save<Preset>, window: &mut Window, cx: &mut App) -> AnyElement {
    let when = match preset {
        Preset::After { .. } => "after".to_string(),
        Preset::At { day, .. } => day.value(),
    };
    let choices = std::iter::once(Choice::new("after", "After")).chain(snooze::DAYS.map(|day| Choice::new(day.value(), day.name()))).collect();
    let (now, choose) = (preset.clone(), change.clone());
    let when = native_select("when", "When", when, choices, move |value, _, cx| {
        let day = snooze::DAYS.into_iter().find(|day: &Day| day.value() == **value);
        let next = match (day, &now) {
            (None, Preset::After { minutes }) => Preset::After { minutes: *minutes },
            (None, Preset::At { .. }) => Preset::After { minutes: 60 },
            (Some(day), Preset::At { time, .. }) => Preset::At { day, time: time.clone() },
            (Some(day), Preset::After { .. }) => Preset::At { day, time: "09:00".into() },
        };
        choose(next, cx);
    });
    let row = div().flex().flex_wrap().items_center().gap(px(8.)).child(when);
    match preset {
        Preset::After { minutes } => {
            let (minutes, (name, size)) = (*minutes, unit(*minutes));
            let set = change.clone();
            let amount = number_field("amount", "Amount".into(), minutes / size, 1..=LONGEST / size, move |amount, _, cx| set(Preset::After { minutes: amount * size }, cx), window, cx);
            let units = [("minutes", "Minutes"), ("hours", "Hours"), ("days", "Days")].map(|(value, label)| Choice::new(value, label)).into();
            let units = native_select("unit", "Unit", name, units, move |value, _, cx| {
                let next = match &**value {
                    "days" => 1440,
                    "hours" => 60,
                    _ => 1,
                };
                change(Preset::After { minutes: (minutes / size * next).min(LONGEST) }, cx);
            });
            row.child(amount).child(units).into_any_element()
        }
        Preset::At { day, time } => {
            let day = *day;
            let field = time_field(time, move |time, cx| change(Preset::At { day, time }, cx), window, cx);
            row.child(described("at", cx)).child(field).into_any_element()
        }
    }
}

/// `<input type="time">`, whose every whole time is taken at once.
fn time_field(time: &str, take: impl Fn(String, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    struct Typed {
        state: Entity<DateState>,
        value: String,
        take: Rc<dyn Fn(String, &mut App)>,
        _heard: Subscription,
    }
    let take: Rc<dyn Fn(String, &mut App)> = Rc::new(take);
    let kept = window.use_keyed_state("time", cx, |_, cx| {
        let state = cx.new(|cx| DateState::new(Kind::Time, time, cx));
        let heard = cx.subscribe(&state, |this: &mut Typed, state, event: &DateEvent, cx| {
            let typed = state.read(cx).value();
            if matches!(event, DateEvent::Change) && !typed.is_empty() && typed != this.value {
                this.value = typed.clone();
                (this.take.clone())(typed, cx);
            }
        });
        Typed { state, value: time.to_string(), take: take.clone(), _heard: heard }
    });
    let state = kept.read(cx).state.clone();
    if kept.read(cx).value != time {
        state.update(cx, |state, cx| state.set_value(time, cx));
    }
    kept.update(cx, |kept, _| (kept.value, kept.take) = (time.to_string(), take));
    date_field(&state, "Time", 14., window, cx).flex_none().rounded(radius::LG).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_written_in_its_largest_whole_unit() {
        assert_eq!([30, 90, 120, 1440, 2160].map(|minutes| unit(minutes).0), ["minutes", "minutes", "hours", "days", "hours"]);
    }

    #[test]
    fn a_new_option_is_the_first_wait_not_used_yet() {
        assert_eq!(next(&snooze::defaults()), Preset::After { minutes: 30 });
        assert_eq!(next(&[30, 60, 120].map(|minutes| Preset::After { minutes })), Preset::After { minutes: 180 });
    }

    #[test]
    fn every_restored_preference_has_a_default_to_write() {
        assert_eq!(RESTORED.len(), 13);
        assert!(RESTORED.iter().all(|(_, _, same)| same(&Prefs::default(), &Prefs::default())));
    }
}
