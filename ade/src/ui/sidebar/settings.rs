//! The sidebar's own rows of the settings, with T3 Code's names: the footer's entries, the threads' rows with the snooze
//! options, the confirmations and the Labs (`sidebar-settings.tsx`). The settings place them; each view here reads the
//! device's preferences and writes them itself.

use std::rc::Rc;

use ade_host::sidebar::views::ViewsState;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Entity, Render, Role, SharedString, Stateful, Subscription, Window, base, div, px};
use jiff::Zoned;
use serde::Serialize;

use super::dialogs::{sized_field, steps};
use super::prefs::{ENTRIES, Prefs, key, set};
use super::snooze::{self, DAYS, Day, MAX_MINUTES, MAX_PRESETS, Preset, UNITS, Unit};
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::menu::{Align, Item, Menu, Trigger};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::{focus_ring, focus_visible, tabular, tooltip};

/// The first width of the window with 16 px beside a row, not 12.
const WIDE: f32 = 640.;

/// Which rows a view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Settings, Threads.
    Threads,
    /// Settings, General, Confirmations.
    Confirmations,
    /// Settings, Labs.
    Labs,
}

/// Rows of a settings group, each under the line that parts it from the one before.
pub struct Rows {
    part: Part,
    locked: bool,
    views: Held<ViewsState>,
    /// The previews say what an option means today; the page is short-lived, so the day it opened will do.
    now: Zoned,
    _watch: Subscription,
}

fn read(views: &Held<ViewsState>, cx: &App) -> Prefs {
    views.data(cx).map_or_else(Prefs::default, |views| Prefs::read(&views.prefs))
}

/// `.sb-setting-description`.
fn note(says: impl Into<SharedString>, cx: &App) -> Div {
    text(div(), 400, 12., 18.).text_color(look(cx).text_muted).child(says.into())
}

/// A small icon in a row: back to the default, or an option less.
fn small_button(id: impl Into<ElementId>, name: SharedString, glyph: &'static str, window: &mut Window, cx: &mut App) -> base::Button {
    let id = id.into();
    let focus = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(px(4.), 0., 2., cx));
    let look = look(cx);
    let (over, front) = (look.surface_muted, look.foreground);
    base::Button::new(id)
        .track_focus(&focus)
        .accessibility_label(name)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded(px(4.))
        .text_color(look.text_muted)
        .hover(move |button| button.bg(over).text_color(front))
        .child(icon(glyph, 14.))
        .children(ring)
}

fn reset(name: &'static str, on: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut App) -> base::Button {
    let name = tr(name, cx);
    tooltip::tip(small_button(name.clone(), name.clone(), "undo-2", window, cx).on_click(move |_, _, cx| on(cx)), name)
}

/// What a field shows while it is typed in: a text that says nothing yet stays until the field is left.
struct Typed {
    field: Entity<InputState>,
    value: String,
    take: Rc<dyn Fn(&str, &mut App)>,
    _heard: Subscription,
}

/// A field of the settings for a number or a time. `take` hears every text and keeps what it can read; Up and Down put
/// what `step` makes of the text.
fn typed(name: &'static str, id: ElementId, value: String, step: fn(&str, i64) -> Option<String>, take: impl Fn(&str, &mut App) + 'static, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let typed = window.use_keyed_state(id, cx, |window, cx| {
        let field = cx.new(|cx| InputState::new(window, cx).default_value(value.clone()));
        let heard = cx.subscribe_in(&field, window, |typed: &mut Typed, field, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let (take, text) = (typed.take.clone(), field.read(cx).value().trim().to_string());
                take(&text, cx);
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                let value = typed.value.clone();
                field.update(cx, |field, cx| field.set_value(value, window, cx));
                cx.notify();
            }
            _ => cx.notify(),
        });
        Typed { field, value: value.clone(), take: Rc::new(|_, _| {}), _heard: heard }
    });
    let state = typed.read(cx).field.clone();
    let changed = typed.update(cx, |typed, _| {
        typed.take = Rc::new(take);
        std::mem::replace(&mut typed.value, value.clone()) != value
    });
    // A change from elsewhere, such as another unit, is shown at once.
    if changed && state.read(cx).value().trim() != value {
        state.update(cx, |field, cx| field.set_value(value, window, cx));
    }
    let keys = typed.clone();
    sized_field(&state, name, 14., window, cx).font_features(tabular()).capture_key_down(move |event, window, cx| {
        let Some(by) = steps(event) else { return };
        cx.stop_propagation();
        let (field, take) = (keys.read(cx).field.clone(), keys.read(cx).take.clone());
        if let Some(next) = step(field.read(cx).value().trim(), by) {
            field.update(cx, |field, cx| field.set_value(next.clone(), window, cx));
            take(&next, cx);
        }
    })
}

/// One more or less, never under one.
fn one_more(text: &str, by: i64) -> Option<String> {
    text.parse::<i64>().ok().map(|amount| amount.saturating_add(by).max(1).to_string())
}

/// A typed amount as the web's number field reads it, `None` out of `1..=most`.
fn amount(text: &str, most: i64) -> Option<i64> {
    let amount = text.parse::<f64>().ok()?.round();
    (1. ..=most as f64).contains(&amount).then_some(amount as i64)
}

/// The kit's select in the row's dress, as wide as its value.
fn choice(id: impl Into<ElementId>, name: &'static str, value: impl Into<SharedString>, cx: &App) -> Select {
    Select::new(id, tr(name, cx), value).w_auto().gap(px(4.)).px(px(8.))
}

impl Rows {
    pub fn new(part: Part, cx: &mut Context<Self>) -> Rows {
        let views = data::views(cx);
        let watch = query::watch(&views, cx);
        Rows { part, locked: false, views, now: Zoned::now(), _watch: watch }
    }

    /// Shows them for reading only, as a project's settings do.
    pub fn lock(&mut self, locked: bool, cx: &mut Context<Self>) {
        self.locked = locked;
        cx.notify();
    }

    fn row(&self, title: &'static str, says: &'static str, reset: Option<AnyElement>, control: impl IntoElement, cx: &App) -> Div {
        let words = div()
            .flex()
            .flex_1()
            .flex_col()
            .gap(px(4.))
            .min_w_0()
            .pr(px(24.))
            .child(text(div(), 500, 14., 20.).text_color(look(cx).foreground).child(tr(title, cx)))
            .child(note(tr(says, cx), cx).max_w(px(672.)));
        div().flex().flex_col().gap(px(8.)).child(div().flex().items_center().gap(px(8.)).child(words).children(reset).child(control))
    }

    fn switch(&self, title: &'static str, says: &'static str, on: bool, to: impl Fn(bool, &mut App) + 'static, cx: &App) -> Div {
        self.row(title, says, None, Switch::new(title, on).name(tr(title, cx)).on_change(move |on, _, cx| to(on, cx)), cx)
    }

    /// A switch for a preference that is on or off.
    fn flag(&self, title: &'static str, says: &'static str, on: bool, key: &'static str, cx: &App) -> Div {
        self.switch(title, says, on, move |on, cx| set(key, on, cx), cx)
    }

    fn threads(&self, prefs: &Prefs, window: &mut Window, cx: &mut App) -> Vec<Div> {
        const DAYS: &str = "Days of inactivity before auto-settle";
        let mut rows = vec![
            self.flag("Pull request cards", "Show the watched pull request, branch and pending checks below the thread title.", prefs.pull_request_cards, key::PULL_REQUEST_CARDS, cx),
            self.flag(
                "Working section",
                "Fold working and monitoring threads into a Working section. They return to the top of the inbox when they need you. The boring sidebar in Labs has no Working section.",
                prefs.working_shelf,
                key::WORKING_SHELF,
                cx,
            ),
            self.switch(
                "Auto-settle inactive threads",
                "Any new activity un-settles a thread automatically.",
                prefs.auto_settle_days.is_some(),
                |on, cx| set(key::AUTO_SETTLE_DAYS, on.then_some(7), cx),
                cx,
            ),
        ];
        if let Some(days) = prefs.auto_settle_days {
            let take = |text: &str, cx: &mut App| {
                if let Some(days) = amount(text, 90) {
                    set(key::AUTO_SETTLE_DAYS, days, cx);
                }
            };
            let days = typed(DAYS, DAYS.into(), days.to_string(), one_more, take, window, cx).w(px(80.));
            rows.push(self.row(DAYS, "Sidebar threads with no activity for this long settle automatically.", None, days, cx));
        }
        let changed = prefs.snooze_presets != snooze::defaults();
        let back = changed.then(|| reset("Reset snooze options to default", |cx| set(key::SNOOZE_PRESETS, snooze::defaults(), cx), window, cx).into_any_element());
        rows.extend([
            self.flag(
                "Keep threads with a PR",
                "Inactivity does not settle threads with a pull request. Merge and close still do.",
                prefs.auto_settle_keep_pull_requests,
                key::AUTO_SETTLE_KEEP_PULL_REQUESTS,
                cx,
            ),
            self.flag("Auto-settle merged threads", "Settle a thread when its pull request merges or closes.", prefs.auto_settle_on_merge, key::AUTO_SETTLE_ON_MERGE, cx),
            self.row("Snooze options", "Choices in every snooze menu, listed soonest first. Weekdays mean the next one after today.", back, div(), cx)
                .child(self.presets(&prefs.snooze_presets, window, cx)),
        ]);
        rows
    }

    fn confirmations(&self, prefs: &Prefs, cx: &App) -> Vec<Div> {
        vec![
            self.flag("Unpin confirmation", "Ask before a thread leaves the pinned section.", prefs.confirm_unpin, key::CONFIRM_UNPIN, cx),
            self.flag("Archive confirmation", "Ask before archiving a thread.", prefs.confirm_archive, key::CONFIRM_ARCHIVE, cx),
            self.flag("Delete confirmation", "Ask before deleting a thread and its history.", prefs.confirm_delete, key::CONFIRM_DELETE, cx),
        ]
    }

    fn labs(&self, prefs: &Prefs, cx: &App) -> Vec<Div> {
        let folders = self.flag(
            "Boring sidebar (group by project)",
            "Group sidebar threads into project folders. Pinned threads stay on top, and Snoozed and Settled stay below the folders.",
            prefs.boring,
            key::BORING,
            cx,
        );
        let lines = prefs
            .boring
            .then(|| self.flag("Two-line folder rows", "Show folder threads on two lines: the title, then the machine and the agent.", prefs.multiline, key::MULTILINE, cx));
        let groups = self.flag(
            "Thread groups",
            "In the sidebar, choose Add to group… or Move to group… (under Organize if shown). Forks and agent-started threads join automatically. Subagents stay separate.",
            prefs.groups_enabled,
            key::GROUPS_ENABLED,
            cx,
        );
        let tint = prefs
            .groups_enabled
            .then(|| self.flag("Group color background", "Tint a thread group and its threads with the group's icon color.", prefs.group_tint, key::GROUP_TINT, cx));
        [Some(folders), lines, Some(groups), tint].into_iter().flatten().collect()
    }

    /// The snooze options, what each adds to the menu today, and the menu's order.
    fn presets(&self, presets: &[Preset], window: &mut Window, cx: &mut App) -> Div {
        let (previews, summary) = {
            let written = snooze::written(cx);
            (snooze::previews(presets, &self.now, &written), snooze::summary(presets, &self.now, &written))
        };
        let look = look(cx);
        let (front, muted) = (look.foreground, look.text_muted);
        let all: Rc<[Preset]> = presets.into();
        let mut list = div().flex().flex_col().gap(px(8.)).pt(px(12.));
        for (at, preview) in previews.into_iter().enumerate() {
            let preview = match preview {
                Ok(option) => vec![div().text_color(front).child(option.label), div().child(option.when)],
                Err(says) => vec![div().child(tr(says, cx))],
            };
            let without = all.clone();
            let name = tr_with("Remove snooze option {number}", &[("number", &(at + 1))], cx);
            let remove = small_button(("remove-option", at), name, "close", window, cx).on_click(move |_, _, cx| {
                let mut presets = without.to_vec();
                presets.remove(at);
                set(key::SNOOZE_PRESETS, presets, cx);
            });
            let option = div()
                .id(("snooze-option", at))
                .role(Role::Group)
                .aria_label(tr_with("Snooze option {number}", &[("number", &(at + 1))], cx))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(preset_fields(&all, at, window, cx))
                .child(text(div(), 400, 12., 16.).flex().flex_1().gap(px(8.)).min_w_0().text_color(muted).children(preview))
                .child(remove);
            list = list.child(option);
        }
        let full = presets.len() >= MAX_PRESETS;
        let focus = window.use_keyed_state("add-option", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., 2., cx));
        let add = text(base::Button::new("add-option"), 500, 12., 16.)
            .track_focus(&focus)
            .accessibility_label(tr("Add option", cx))
            .disabled(full)
            .relative()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(muted)
            .map(|add| if full { add.opacity(0.5) } else { add.hover(move |add| add.text_color(front)) })
            .on_click(move |_, _, cx| {
                let presets: Vec<Preset> = all.iter().cloned().chain([snooze::another(&all)]).collect();
                set(key::SNOOZE_PRESETS, presets, cx);
            })
            .child(icon("plus", 14.))
            .child(tr("Add option", cx))
            .children(ring);
        let limit = full.then(|| note(tr_with("Up to {count} options", &[("count", &MAX_PRESETS)], cx), cx));
        list.child(note(summary, cx)).child(div().flex().flex_wrap().items_center().gap(px(8.)).child(add).children(limit))
    }
}

/// When one option wakes a thread: after a wait, or on a day at a time.
fn preset_fields(all: &Rc<[Preset]>, at: usize, window: &mut Window, cx: &mut App) -> Div {
    let put = {
        let all = all.clone();
        Rc::new(move |preset: Preset, cx: &mut App| {
            let mut presets = all.to_vec();
            presets[at] = preset;
            set(key::SNOOZE_PRESETS, presets, cx);
        })
    };
    let preset = all[at].clone();
    let when = match &preset {
        Preset::After { .. } => "after".to_string(),
        Preset::At { day, .. } => day.value(),
    };
    let days = DAYS.iter().map(|day| Choice::new(day.value(), tr(day.name(), cx)));
    let days: Vec<Choice> = std::iter::once(Choice::new("after", tr("After", cx))).chain(days).collect();
    let (of, to) = (preset.clone(), put.clone());
    let when = choice(("when", at), "When", when, cx).options(days).on_change(move |value, _, cx| {
        let day = DAYS.iter().find(|day| day.value() == value.as_ref());
        to(moved(&of, day.copied()), cx);
    });
    let fields = div().flex().flex_wrap().items_center().gap(px(8.)).child(when);
    match preset {
        Preset::After { minutes } => {
            let unit = Unit::of(minutes);
            let take = put.clone();
            let wait = typed(
                "Amount",
                ("amount", at).into(),
                (minutes / unit.minutes()).to_string(),
                one_more,
                move |text, cx| {
                    if let Some(amount) = amount(text, MAX_MINUTES / unit.minutes()) {
                        take(Preset::After { minutes: amount * unit.minutes() }, cx);
                    }
                },
                window,
                cx,
            );
            let units: Vec<Choice> = ["Minutes", "Hours", "Days"].into_iter().zip(UNITS).map(|(label, (_, name))| Choice::new(name, tr(label, cx))).collect();
            let units = choice(("unit", at), "Unit", unit.name(), cx)
                .options(units)
                .on_change(move |value, _, cx| put(Preset::After { minutes: (minutes / unit.minutes() * Unit::named(value).minutes()).min(MAX_MINUTES) }, cx));
            fields.child(wait.w(px(80.))).child(units)
        }
        Preset::At { day, time } => {
            let take = move |text: &str, cx: &mut App| {
                if snooze::time(text).is_some() {
                    put(Preset::At { day, time: text.into() }, cx);
                }
            };
            fields.child(note(tr("at", cx), cx)).child(typed("Time", ("time", at).into(), time, snooze::later, take, window, cx).w(px(80.)))
        }
    }
}

/// An option moved to a day, or to a wait with none; what it had of the new kind stays.
fn moved(preset: &Preset, day: Option<Day>) -> Preset {
    match (preset, day) {
        (Preset::After { .. }, None) => preset.clone(),
        (Preset::At { .. }, None) => Preset::After { minutes: 60 },
        (Preset::At { time, .. }, Some(day)) => Preset::At { day, time: time.clone() },
        (Preset::After { .. }, Some(day)) => Preset::At { day, time: "09:00".into() },
    }
}

impl Render for Rows {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = read(&self.views, cx);
        let rows = match self.part {
            Part::Threads => self.threads(&prefs, window, cx),
            Part::Confirmations => self.confirmations(&prefs, cx),
            Part::Labs => self.labs(&prefs, cx),
        };
        let line = fade(look(cx).border, 0.5);
        let beside = if window.viewport_size().width >= px(WIDE) { 16. } else { 12. };
        let rows = rows.into_iter().enumerate().map(|(at, row)| row.py(px(12.)).px(px(beside)).when(at > 0, |row| row.border_t_1().border_color(line)));
        let cover = self.locked.then(|| div().absolute().inset_0().occlude());
        div().relative().flex().flex_col().children(rows).children(cover)
    }
}

/// The footer's optional entries, each on or off on this device: the control of the settings' row "Navigation entries".
pub struct Navigation {
    views: Held<ViewsState>,
    _watch: Subscription,
}

impl Navigation {
    pub fn new(cx: &mut Context<Self>) -> Navigation {
        let views = data::views(cx);
        let watch = query::watch(&views, cx);
        Navigation { views, _watch: watch }
    }
}

impl Render for Navigation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = read(&self.views, cx);
        let summary = SharedString::from(prefs.navigation_summary());
        let name = tr_with("Navigation entries: {summary}", &[("summary", &summary)], cx);
        let hidden = prefs.hidden_navigation;
        let back = (!hidden.is_empty()).then(|| reset("Show all navigation entries", |cx| store(&[], cx), window, cx));
        let trigger = move |trigger: Trigger| Opener { summary, name, open: trigger.open, focus: trigger.focus };
        let menu = Menu::new("navigation-entries").align(Align::End).trigger(trigger).content(move |items, _, cx| {
            items.items(ENTRIES.map(|entry| {
                let hidden = hidden.clone();
                let shows = !hidden.contains(&entry);
                Item::new(tr(entry.label(), cx)).checked(shows).stays_open().on_select(move |_, cx| {
                    let next: Vec<_> = hidden.iter().copied().filter(|each| *each != entry).chain(shows.then_some(entry)).collect();
                    store(&next, cx);
                })
            }))
        });
        div().flex().flex_none().items_center().gap(px(8.)).children(back).child(menu)
    }
}

fn store(hidden: &(impl Serialize + ?Sized), cx: &mut App) {
    set(key::HIDDEN_NAVIGATION, hidden, cx);
}

/// `.sb-select-trigger`.
#[derive(IntoElement)]
struct Opener {
    summary: SharedString,
    name: SharedString,
    open: bool,
    focus: gpui_kit::FocusHandle,
}

impl RenderOnce for Opener {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = focus_visible(&self.focus, window).then(|| focus_ring(px(8.), 1., 2., cx));
        let look = look(cx);
        let over = look.surface_muted;
        text(base::Button::new("navigation-entries-trigger"), 400, 14., 20.)
            .track_focus(&self.focus)
            .accessibility_label(self.name)
            .aria_expanded(self.open)
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .min_w(px(160.))
            .h(px(32.))
            .px(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(look.border)
            .text_color(look.foreground)
            .hover(move |button| button.bg(over))
            .child(self.summary)
            .child(icon("chevron-down", 14.))
            .children(ring)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_keeps_what_its_new_kind_has_too() {
        let (wait, day) = (Preset::After { minutes: 90 }, Preset::At { day: Day::Today, time: "18:00".into() });
        assert_eq!(moved(&wait, None), wait);
        assert_eq!(moved(&day, None), Preset::After { minutes: 60 });
        assert_eq!(moved(&day, Some(Day::Friday)), Preset::At { day: Day::Friday, time: "18:00".into() });
        assert_eq!(moved(&wait, Some(Day::Friday)), Preset::At { day: Day::Friday, time: "09:00".into() });
    }

    #[test]
    fn an_amount_is_whole_and_in_its_range() {
        assert_eq!(["7", "2.6", "0", "-3", "", "91", "x"].map(|text| amount(text, 90)), [Some(7), Some(3), None, None, None, None, None]);
        assert_eq!([one_more("1", -1), one_more("9", 1), one_more("", 1)], [Some("1".into()), Some("10".into()), None]);
    }
}
