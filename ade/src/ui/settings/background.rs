//! Settings → Background activity: the profile the background checks follow, with the user's own values under Custom,
//! the hold on the computer's wake while agents work, and what a start does with the threads a quit cut off; the keep
//! awake button of the sidebar's footer, and the schedule for the repeating work of the other pages
//! (`background-settings.tsx`, `background-ipc.ts`, `background-awake.tsx`, `background-probe.ts`).
//! Adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx and BackgroundActivitySettings.tsx at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;
use std::time::Duration;

use ade_host::background::{self as host_background, BackgroundState, Schedule, Values};
use gpui_kit::component::input::{Escape, InputEvent};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Role, SharedString, Subscription, Task, Toggled, Window, div, px};

use super::Place;
pub use super::background_model::paused;
use super::background_model::{INTERVALS, Interval, PAUSES, PROFILES, awake_line, awake_title, failure_delay, pause_line, report_line, skip_label, summary};
use super::device::combo;
use super::layout::{Group, Row, Save, Section, follow, inert, press, problem};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::tooltip::Tooltip;

const STATE: &str = "background/state";
const SCHEDULE: &str = "background/schedule";
const CHANGED: &str = "background-state";

/// The profile, the switches and what this start resumed. Runs no system tool.
fn state(window: &mut Window, cx: &mut App) -> Held<BackgroundState> {
    let held = query::blocking(STATE, |app| Ok(host_background::background_state(app)), cx);
    query::refresh_on(CHANGED, STATE, cx);
    follow(&held, window, cx);
    held
}

/// Runs `act` every `every` for as long as the caller is drawn.
fn again(id: &'static str, every: Duration, act: fn(&mut App), window: &mut Window, cx: &mut App) {
    window.use_keyed_state((id, every.as_millis() as u64), cx, |_, cx| {
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(every).await;
                cx.update(act);
            }
        })
    });
}

/// How the repeating work runs now, for whoever is drawn: None until the host answers. It asks for the lock and the
/// battery again when the answer runs out and after every change of the settings.
pub fn schedule(window: &mut Window, cx: &mut App) -> Option<Schedule> {
    let held = query::query(SCHEDULE, host_background::background_schedule, cx);
    query::refresh_on(CHANGED, SCHEDULE, cx);
    follow(&held, window, cx);
    let now = held.data(cx).map(|schedule| **schedule);
    // A schedule that could not be read is asked for again in a minute.
    let good = now.map_or(60, |now| now.power_check_seconds.max(1));
    again("schedule", Duration::from_secs(good.into()), |cx| query::invalidate(SCHEDULE, cx), window, cx);
    now
}

/// Runs `task` once every `every` until it is dropped, first one interval from now. A run starts only while `free`
/// holds (nothing the user started runs there) and no turn runs; one that may not start is skipped, not made up for.
/// The next wait begins when a run ends, so two never overlap, and a failed run waits longer each time.
pub fn repeat_while_idle(every: Duration, free: impl Fn(&App) -> bool + 'static, task: impl Fn(&mut App) -> Task<Result<(), String>> + 'static, cx: &App) -> Task<()> {
    cx.spawn(async move |cx| {
        let mut failures = 0;
        loop {
            cx.background_executor().timer(failure_delay(failures, every)).await;
            if !cx.update(|cx| free(cx) && !cx.windows().is_empty()) {
                continue;
            }
            let busy = cx.update(|cx| host::blocking(|app| ade_host::window::working(app.state()), cx)).await;
            // The answer took a moment: the user may have started a command meanwhile.
            let run = cx.update(|cx| (!busy && free(cx)).then(|| task(cx)));
            if let Some(run) = run {
                failures = if run.await.is_ok() { 0 } else { failures + 1 };
            }
        }
    })
}

// --- The section ---------------------------------------------------------------------------------------------------

/// The row a change was made in, which shows what went wrong with it.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Activity,
    Awake,
    Resume,
    Stay,
    Login,
}

#[derive(Default)]
struct Changes {
    on_the_way: usize,
    /// Custom's values as the last change sent them. A second change made before the page shows the answer builds on
    /// them, so two fields edited in a row do not undo each other.
    sent: Option<Values>,
    failure: Option<(At, SharedString)>,
    /// Counts the failures, so an interval shows what is saved again after one.
    failures: usize,
}

type Answer = Result<BackgroundState, String>;

fn change(changes: &Entity<Changes>, at: At, act: impl FnOnce(&App) -> Task<Answer>, cx: &mut App) {
    let answer = act(cx);
    changes.update(cx, |changes, cx| {
        changes.on_the_way += 1;
        changes.failure = None;
        cx.notify();
        cx.spawn(async move |changes, cx| {
            let answer = answer.await;
            let _ = changes.update(cx, |changes, cx| {
                changes.on_the_way -= 1;
                if changes.on_the_way == 0 {
                    changes.sent = None;
                }
                match answer {
                    Ok(state) => query::set(STATE, state, cx),
                    Err(error) => {
                        changes.failure = Some((at, error.into()));
                        changes.failures += 1;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    });
}

/// A change the host makes at once, off the thread that draws.
fn at_once(act: impl FnOnce(ade_host::shell::AppHandle) -> Answer + Send + 'static) -> impl FnOnce(&App) -> Task<Answer> {
    move |cx| host::blocking(act, cx)
}

pub(super) fn rows(_: &Place, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let title = tr("Background activity", cx);
    let held = state(window, cx);
    // The login item is a file, which may be gone or back since the page was last open.
    window.use_keyed_state("opened", cx, |_, cx| cx.defer(|cx| query::invalidate(STATE, cx)));
    // The turns that run and the hold change without an event.
    again("refresh", Duration::from_secs(5), |cx| query::invalidate(STATE, cx), window, cx);
    let schedule = schedule(window, cx);
    let Some(state) = held.data(cx).cloned() else {
        let Some(error) = held.error(cx).cloned() else { return Vec::new() };
        let words = tr_with("Agent could not read these settings ({error}). It asks again while this page shows.", &[("error", &error)], cx);
        let row = Row::new(title.clone()).id("background-activity").status(Some(problem(words, cx)));
        return vec![Section::new(title).id("background-section").hidden().child(Group::new().child(row)).into_any_element()];
    };
    let changes = window.use_keyed_state("changes", cx, |_, _| Changes::default());
    let failure = changes.read(cx).failure.clone();
    let status = |at: At, words: SharedString, cx: &App| {
        let failed = failure.as_ref().filter(|(failed, _)| *failed == at).map(|(_, error)| problem(error.clone(), cx));
        let named = match at {
            At::Awake => "keep-awake-status",
            At::Resume => "resume-report",
            _ => "background-pause",
        };
        div().children(failed).child(div().id("status").data("testid", named).role(Role::Status).child(words))
    };
    let guard = |locked: bool, title: SharedString, control: AnyElement, window: &mut Window, cx: &mut App| {
        if !locked {
            return control;
        }
        let reason = tr("The machine's policy sets this, so it cannot be changed here.", cx);
        inert("locked", reason, title, control, window, cx).into_any_element()
    };

    let activity = &state.activity;
    let saving = changes.read(cx).on_the_way > 0;
    let options = PROFILES.map(|(profile, name)| (profile, tr(name, cx))).to_vec();
    let (now, turn) = (activity.profile, changes.clone());
    // No second choice while the first is being saved.
    let choose = combo(tr("Background activity profile", cx), now, options, saving, move |profile, cx| {
        if profile != now {
            change(&turn, At::Activity, at_once(move |app| host_background::background_set_profile(app, profile)), cx);
        }
    });
    let choose = guard(activity.locked, title.clone(), choose.into_any_element(), window, cx);
    let paused = schedule.map(|schedule| tr(pause_line(schedule.paused), cx)).unwrap_or_default();
    let mut row = Row::new(title.clone()).id("background-activity").managed(activity.locked).description(summary(&activity.values, cx)).status(Some(status(At::Activity, paused, cx))).control(choose);
    if !activity.locked && (now != host_background::Profile::Balanced || activity.has_custom) {
        let changes = changes.clone();
        row = row.reset(tr("Reset background activity to default", cx), move |_, cx| change(&changes, At::Activity, at_once(host_background::background_reset_activity), cx));
    }
    let mut group = Group::new().child(row);
    if now == host_background::Profile::Custom {
        let custom = changes.read(cx).sent.unwrap_or(activity.custom);
        let set = {
            let (changes, stored) = (changes.clone(), activity.custom);
            Rc::new(move |edit: &dyn Fn(&mut Values), cx: &mut App| {
                let mut values = changes.read(cx).sent.unwrap_or(stored);
                edit(&mut values);
                changes.update(cx, |changes, _| changes.sent = Some(values));
                change(&changes, At::Activity, at_once(move |app| host_background::background_set_custom(app, values)), cx);
            })
        };
        let failures = changes.read(cx).failures;
        for interval in &INTERVALS {
            let (set, seconds) = (set.clone(), interval.seconds);
            let stored = *seconds(&mut activity.custom.clone());
            let save = move |next: u32, cx: &mut App| set(&move |values| *seconds(values) = next, cx);
            group = group.child(interval_row(interval, stored, failures, activity.locked, save, window, cx));
        }
        for (id, title, pauses) in PAUSES {
            let (set, title) = (set.clone(), tr(title, cx));
            let on = *pauses(&mut custom.clone());
            let switch = Switch::new("switch", on).name(title.clone()).disabled(activity.locked).on_change(move |on, _, cx| set(&move |values| *pauses(values) = on, cx));
            group = group.child(Row::new(title).id(id).control(switch));
        }
    }
    let first = Section::new(title).id("background-section").hidden().child(group);

    let switch = |at: At, title: &'static str, on: bool, set: fn(ade_host::shell::AppHandle, bool) -> Answer, cx: &App| {
        let changes = changes.clone();
        Switch::new("switch", on).name(tr(title, cx)).on_change(move |on, _, cx| change(&changes, at, at_once(move |app| set(app, on)), cx)).into_any_element()
    };
    let (awake, resume, stay) = (&state.awake, &state.resume, &state.stay);

    let title = "Keep awake while agents work";
    let control = switch(At::Awake, title, awake.enabled, host_background::background_set_keep_awake, cx);
    let words = "Stop the computer from going to sleep while agents are working, and let it sleep once they finish. Closing a laptop lid still puts it to sleep.";
    let control = guard(awake.locked, tr(title, cx), control, window, cx);
    let awake = Row::new(tr(title, cx)).id("keep-awake-while-agents-work").managed(awake.locked).description(tr(words, cx)).status(Some(status(At::Awake, awake_line(awake, cx), cx))).control(control);

    let title = "Continue threads after restarts";
    let control = switch(At::Resume, title, resume.enabled, host_background::background_set_resume, cx);
    let words = "Automatically resume interrupted threads after an update, a crash or a restart of this computer. A thread that waits for your approval, your answer or a secret is left as it was, and so are an archived one, one whose turn had ended and one whose resume was cut off {limit} times in a row.";
    let control = guard(resume.locked, tr(title, cx), control, window, cx);
    let resumed = resume.report.resumed.iter().map(|entry| (&entry.title, tr("Resumed.", cx)));
    let entries: Vec<_> = resumed.chain(resume.report.skipped.iter().map(|entry| (&entry.title, skip_label(entry.reason, resume.limit, cx)))).collect();
    let secondary = look(cx).text_secondary;
    let entries = (!entries.is_empty()).then(|| {
        let lines = entries.into_iter().enumerate().map(|(at, (title, note))| {
            let title = if title.is_empty() { tr("Untitled thread", cx) } else { title.clone().into() };
            div().id(at).role(Role::ListItem).flex().flex_col().child(title).child(div().text_color(secondary).child(note))
        });
        text(div(), 400, 12., 16.).id("threads").role(Role::List).aria_label(tr("Threads cut off before this start", cx)).flex().flex_col().gap(px(6.)).children(lines.collect::<Vec<_>>())
    });
    let resume = Row::new(tr(title, cx))
        .id("continue-threads-after-server-update")
        .managed(resume.locked)
        .description(tr_with(words, &[("limit", &resume.limit)], cx))
        .status(Some(status(At::Resume, report_line(&resume.report, cx), cx)))
        .control(control)
        .children(entries);

    let failed = |at: At, cx: &App| failure.as_ref().filter(|(failed, _)| *failed == at).map(|(_, error)| problem(error.clone(), cx));
    let title = "Keep working after the window closes";
    let control = switch(At::Stay, title, stay.enabled, host_background::background_set_stay, cx);
    let words = "Closing the window hides it. Bots and scheduled tasks go on until you quit Agent. Open Agent again to bring the window back. Nothing runs while the computer sleeps.";
    let control = guard(stay.locked, tr(title, cx), control, window, cx);
    let hides = Row::new(tr(title, cx)).id("keep-working-without-the-window").managed(stay.locked).description(tr(words, cx)).status(failed(At::Stay, cx)).control(control);

    let title = tr("Start Agent at login", cx);
    let login = changes.clone();
    let control = Switch::new("switch", stay.at_login)
        .name(title.clone())
        .on_change(move |on, _, cx| change(&login, At::Login, move |cx| host::call(move |app| host_background::background_set_login(app, on), cx), cx));
    let words = "Agent starts without its window when you log in to this computer, so scheduled work is not missed after a restart.";
    let login = Row::new(title).id("start-agent-at-login").description(tr(words, cx)).status(failed(At::Login, cx)).control(control);

    let second = Section::new(tr("While agents work", cx)).id("background-agents").child(Group::new().child(awake).child(resume).child(hides).child(login));
    vec![first.into_any_element(), second.into_any_element()]
}

/// One of Custom's intervals: saved when the field is left or Enter is pressed, and never as a value out of bounds.
fn interval_row(interval: &'static Interval, stored: u32, failures: usize, locked: bool, save: impl Fn(u32, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    struct Typed {
        input: Entity<InputState>,
        stored: u32,
        failures: usize,
        /// The value on its way to the host, so Enter and then leaving the field save it once.
        asked: Option<u32>,
        /// A value out of bounds was to be saved, until the field is typed in again.
        refused: bool,
        save: Save<u32>,
        _typed: Subscription,
    }
    let save: Save<u32> = Rc::new(save);
    let typed = window.use_keyed_state(interval.id, cx, |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(stored.to_string()));
        let heard = cx.subscribe(&input, |this: &mut Typed, input, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                this.refused = false;
                cx.notify();
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => match interval.parse(&input.read(cx).value()) {
                None => {
                    this.refused = true;
                    cx.notify();
                }
                Some(next) if next != this.stored && Some(next) != this.asked => {
                    this.asked = Some(next);
                    let save = this.save.clone();
                    cx.defer(move |cx| save(next, cx));
                }
                Some(_) => {}
            },
            _ => {}
        });
        Typed { input, stored, failures, asked: None, refused: false, save: save.clone(), _typed: heard }
    });
    let input = typed.read(cx).input.clone();
    // The field shows what is saved again once the saved value changes, and after a change the host refused.
    if (typed.read(cx).stored, typed.read(cx).failures) != (stored, failures) {
        input.update(cx, |input, cx| input.set_value(stored.to_string(), window, cx));
        typed.update(cx, |typed, _| (typed.stored, typed.failures, typed.asked, typed.refused) = (stored, failures, None, false));
    }
    typed.update(cx, |typed, _| typed.save = save);
    let invalid = typed.read(cx).refused;
    let error = invalid.then(|| problem(interval.error(cx), cx));
    let title = tr(interval.title, cx);
    let border = look(cx).border;
    let field = Input::new(&input, title.clone())
        .number(interval.range(), 1.)
        .invalid(invalid)
        .disabled(locked)
        .w(px(80.))
        .px(px(8.))
        .rounded(radius::LG)
        .border_color(border)
        .bg(gpui_kit::transparent_black());
    // Escape puts the saved value back first; pressed again it closes the page.
    let field = div().flex_none().child(field).capture_action(move |_: &Escape, window, cx| {
        let kept = typed.read(cx).stored.to_string();
        if *input.read(cx).value() == *kept {
            return;
        }
        cx.stop_propagation();
        input.update(cx, |input, cx| input.set_value(kept, window, cx));
        typed.update(cx, |typed, cx| {
            typed.refused = false;
            cx.notify();
        });
    });
    Row::new(title).id(interval.id).description(interval.describe(cx)).managed(locked).status(error).control(field).into_any_element()
}

// --- The footer's button ---------------------------------------------------------------------------------------------

/// The keep awake button of the sidebar's footer: pressed while `keep_awake` is on and warm while the host holds the
/// computer awake. `running` is any number that changes when a turn starts or ends in the window: the button reads the
/// hold again then, and when the pointer reaches it.
pub fn keep_awake_button(running: usize, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let held = state(window, cx);
    window.use_keyed_state(("keep awake", running), cx, |_, cx| {
        // A turn's end reaches the window about when the host drops the hold, so it asks once more a second later.
        cx.spawn(async move |_, cx| {
            cx.update(|cx| query::invalidate(STATE, cx));
            cx.background_executor().timer(Duration::from_secs(1)).await;
            cx.update(|cx| query::invalidate(STATE, cx));
        })
    });
    let awake = held.data(cx)?.awake.clone();
    let changes = window.use_keyed_state("keep awake changes", cx, |_, _| Changes::default());
    let failure = changes.read(cx).failure.clone().map(|(_, error)| error);
    let policy = super::policy::policy(cx).filter(|_| awake.locked);
    let title = failure.clone().unwrap_or_else(|| {
        let managed = policy.map(|policy| format!(" {}", tr_with("Managed by {organization}.", &[("organization", &policy.owner)], cx)));
        format!("{}{}", tr(awake_title(&awake), cx), managed.unwrap_or_default()).into()
    });
    let button = press("keep awake", tr("Keep awake while agents work", cx), radius::MD, 1., window, cx);
    let look = look(cx);
    let (over, strong) = (look.surface_muted, look.foreground);
    let (rest, over_text) = match (failure.is_some(), awake.held, awake.enabled) {
        (true, ..) => (look.danger, look.danger),
        (_, true, _) => (look.warning, look.warning),
        (_, _, true) => (strong, strong),
        _ => (look.text_secondary, strong),
    };
    let button = button
        .p(px(6.))
        .text_color(rest)
        .hover(move |style| style.bg(over).text_color(over_text))
        .aria_toggled(if awake.enabled { Toggled::True } else { Toggled::False })
        .when(!awake.enabled, |button| button.opacity(0.5))
        .on_hover(|over, _, cx| {
            if *over {
                query::invalidate(STATE, cx);
            }
        })
        // Not disabled: the button keeps the focus and its tooltip, which says the policy sets it.
        .map(|button| {
            if awake.locked {
                button.cursor_not_allowed()
            } else {
                button.on_click(move |_, _, cx| change(&changes, At::Awake, at_once(move |app| host_background::background_set_keep_awake(app, !awake.enabled)), cx))
            }
        })
        .child(icon("sun", 16.));
    Some(Tooltip::text(title).on(button).into_any_element())
}
