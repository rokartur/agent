//! Which account a new thread starts on, the percent it is left at, and what is used of each one
//! (`agent-account-limits.tsx`).

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, CursorStyle, Entity, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Role, SharedString, Task, Window, canvas, div, px, relative,
};
use serde_json::Value;

use super::accounts::Usage;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_visible, tabular};
use crate::ui::settings::layout::{Group as Rows, Row};
use crate::ui::settings::limits::{Group, Kind, Limits, field, save_limit};
use crate::ui::usage::model::{ago, resets_in};

const START_ON: [(&str, &str, &str); 3] = [
    ("order", "Account order", "The default account, or the first one below its limit."),
    ("soonest-reset", "Soonest reset", "The subscription whose week resets first, so nothing left of it is lost."),
    ("least-used", "Least used", "The subscription with the most room left."),
];

/// The percent an account is left at, and whether it is its own; 0 when switching is off.
pub fn switch_percent(limits: &Value, provider: &str, name: &str) -> (f32, bool) {
    let shared: f32 = limits["switch_at_percent"].as_str().and_then(|percent| percent.parse().ok()).unwrap_or(0.);
    let own = limits["switch_at"][provider][name].as_f64().filter(|_| shared > 0.);
    (own.map_or(shared, |own| own as f32), own.is_some())
}

pub fn peak(usage: Option<&Usage>) -> f32 {
    usage.into_iter().flat_map(|usage| &usage.windows).fold(0., |peak, window| (window.used as f32).max(peak))
}

pub fn rules(limits: &Limits, window: &mut Window, cx: &mut App) -> AnyElement {
    let start = limits.data["start_on"].as_str().unwrap_or("order");
    let at = START_ON.iter().position(|known| known.0 == start).unwrap_or(0);
    let name = tr("New threads start on", cx);
    let disabled = limits.disabled;
    let options = START_ON.map(|(_, label, _)| tr(label, cx));
    let choose = SegmentedControl::new("start-on", name.clone(), options, at).on_choose(move |at, _, cx| {
        if !disabled {
            save_limit(Group::Accounts, "start_on", Some(START_ON[at].0.into()), cx).detach();
        }
    });
    let starts = Row::new(name).description(tr(START_ON[at].2, cx)).child(div().flex().pb(px(8.)).when(disabled, |row| row.opacity(0.5)).child(choose));
    let words = tr("For every account without a line of its own. The fuller window counts. Enter 0 to never switch.", cx);
    let switches = field(limits, "switch_at_percent", tr("Switch accounts at (%)", cx), words, Kind::Percent, window, cx);
    Rows::new().id("agent-account-rules").child(starts).child(switches).into_any_element()
}

/// The names stand 52 px beside the bars, and what they say 136 px after them.
const NAMES: f32 = 52.;
const WORDS: f32 = 136.;
/// Half of what a pointer can hold the line by.
const GRIP: f32 = 8.;

/// The line while it follows the pointer or the arrow keys: it is saved once let go.
#[derive(Default)]
struct Line {
    at: Option<f32>,
    held: bool,
    saving: bool,
    /// The last percent saved, until the row is drawn with it.
    saved: Option<f32>,
    bounds: Bounds<Pixels>,
}

/// Where a pointer at `x` puts the line: the first percent at least, since 0 means never.
fn percent_at(bounds: Bounds<Pixels>, x: Pixels) -> f32 {
    (f32::from(x - bounds.left()) / f32::from(bounds.size.width).max(1.) * 100.).round().clamp(1., 100.)
}

fn keyed(key: &str, at: f32) -> Option<f32> {
    let next = match key {
        "left" | "down" => at - 1.,
        "right" | "up" => at + 1.,
        "pagedown" => at - 10.,
        "pageup" => at + 10.,
        "home" => 1.,
        "end" => 100.,
        _ => return None,
    };
    Some(next.clamp(1., 100.))
}

/// Keeps the percentage an account switches at.
type Save = Rc<dyn Fn(f32, &mut App) -> Task<Result<(), String>>>;

/// Saves where the line stands, one save at a time: a key pressed meanwhile is saved after it.
fn keep(line: &Entity<Line>, save: Save, cx: &mut App) {
    let Some(at) = line.read(cx).at else { return };
    line.update(cx, |line, _| line.saving = true);
    let (line, saved) = (line.clone(), save(at, cx));
    cx.spawn(async move |cx| {
        let failed = saved.await.is_err();
        cx.update(|cx| {
            line.update(cx, |line, cx| {
                line.saving = false;
                line.saved = Some(at);
                if failed {
                    line.at = None;
                }
                cx.notify();
            });
            if !line.read(cx).held && line.read(cx).at != Some(at) {
                keep(&line, save, cx);
            }
        });
    })
    .detach();
}

/// What is used of the account `name`, with one line across its bars at the percent it is left at.
#[allow(clippy::too_many_arguments)]
pub fn bars(name: &str, usage: &Usage, (percent, own): (f32, bool), now: i64, locked: bool, save: Save, window: &mut Window, cx: &mut App) -> AnyElement {
    let line = window.use_keyed_state("line", cx, |_, _| Line::default());
    line.update(cx, |line, _| {
        if line.saved.take().is_some_and(|saved| line.at == Some(saved)) && !line.held {
            line.at = None;
        }
    });
    let at = line.read(cx).at.unwrap_or(percent);
    let rows = usage.windows.iter().enumerate().map(|(index, window)| {
        let used = (window.used + 0.5).floor() as f32;
        let title = match window.window.as_str() {
            "5h" => tr("5 h", cx),
            "week" => tr("Week", cx),
            "month" => tr("Month", cx),
            other => SharedString::from(other.to_string()),
        };
        let look = look(cx);
        let color = if used >= 100. {
            look.danger
        } else if at > 0. && window.used as f32 >= at {
            look.warning
        } else {
            look.accent
        };
        let bar = div()
            .id(("bar", index))
            .role(Role::ProgressIndicator)
            .aria_label(format!("{name} {title}"))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value(used.min(100.).into())
            .h(px(6.))
            .min_w_0()
            .flex_1()
            .overflow_hidden()
            .rounded_full()
            .bg(look.surface_muted)
            .child(div().h_full().rounded_full().w(relative(used.min(100.) / 100.)).bg(color));
        let reset = window.resets_at.map(|at| format!(" · {}", resets_in(at as i64, now)));
        let words =
            div().flex_none().w(px(WORDS)).flex().justify_end().font_features(tabular()).child(text(div(), 500, 12., 16.).text_color(look.foreground).child(format!("{used}%"))).children(reset);
        div().flex().items_center().child(div().flex_none().w(px(NAMES)).child(title)).child(bar).child(words)
    });
    let rows = rows.collect::<Vec<_>>();
    let threshold = (percent > 0.).then(|| threshold(name, at, percent, own || line.read(cx).at.is_some(), locked, line, save, window, cx));
    text(div(), 400, 12., 16.).relative().text_color(look(cx).text_secondary).pt(px(16.)).flex().flex_col().gap(px(6.)).children(rows).children(threshold).into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn threshold(name: &str, at: f32, percent: f32, own: bool, locked: bool, line: Entity<Line>, save: Save, window: &mut Window, cx: &mut App) -> AnyElement {
    let focus = window.use_keyed_state("line focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let commit: Rc<dyn Fn(&mut App)> = {
        let line = line.clone();
        Rc::new(move |cx| {
            if line.read(cx).saving {
                return;
            }
            if line.read(cx).at != Some(percent) {
                return keep(&line, save.clone(), cx);
            }
            line.update(cx, |line, cx| {
                line.at = None;
                cx.notify();
            });
        })
    };
    let ring = focus_visible(&focus, window).then(|| div().absolute().inset_0().rounded(radius::SM).border_2().border_color(look(cx).accent));
    let says = tr_with("Switch from {account} at", &[("account", &name)], cx);
    let value = tr_with("{percent}% used", &[("percent", &at)], cx);
    let grip = div()
        .id("switch line")
        .role(Role::Slider)
        .data("value", at)
        .aria_label(says)
        .aria_value(value)
        .aria_numeric_value(at.into())
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .track_focus(&focus.clone().tab_stop(!locked))
        .absolute()
        .top(px(14.))
        .bottom_0()
        .left(relative(at / 100.))
        .ml(px(-GRIP))
        .w(px(2. * GRIP))
        .flex()
        .justify_center()
        .child(div().w(px(2.)).h_full().bg(look(cx).foreground))
        .children(ring);
    let grip = if locked {
        grip.into_any_element()
    } else {
        let (holds, keys, up) = (line.clone(), line.clone(), commit.clone());
        let grip = grip
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _, cx| {
                holds.update(cx, |line, _| line.held = true);
                cx.stop_propagation();
            })
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                // Two presses may come between two frames.
                if let Some(next) = keyed(&event.keystroke.key, keys.read(cx).at.unwrap_or(percent)) {
                    cx.stop_propagation();
                    keys.update(cx, |line, cx| {
                        line.at = Some(next);
                        cx.notify();
                    });
                }
            })
            .on_key_up(move |_, _, cx| up(cx));
        Tooltip::text(tr("Drag to set when a thread leaves this account", cx)).on(grip).into_any_element()
    };
    // Leaving it saves what the keys set.
    let left = commit.clone();
    window.use_keyed_state(("line blur", percent as usize), cx, |window, cx| cx.on_blur(&focus, window, move |_, _, cx| left(cx)));
    let follow = {
        let (measured, held) = (line.clone(), line);
        canvas(
            move |bounds, _, cx| measured.update(cx, |line, _| line.bounds = bounds),
            move |_, (), window, _| {
                let moved = held.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if !phase.bubble() || !moved.read(cx).held {
                        return;
                    }
                    let next = percent_at(moved.read(cx).bounds, event.position.x);
                    if moved.read(cx).at != Some(next) {
                        moved.update(cx, |line, cx| {
                            line.at = Some(next);
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() && held.read(cx).held {
                        held.update(cx, |line, _| line.held = false);
                        commit(cx);
                    }
                });
            },
        )
    };
    let label = div().absolute().top_0().left(relative(at / 100.)).w(px(0.)).flex().justify_center().child(div().flex_none().whitespace_nowrap().font_features(tabular()).child(format!("{at}%")));
    div().absolute().top_0().bottom_0().left(px(NAMES)).right(px(WORDS)).when(!own, |line| line.opacity(0.6)).child(follow.absolute().size_full()).child(label).child(grip).into_any_element()
}

/// What an account without bars says instead, and what went wrong with the last read.
pub fn usage_note(usage: &Usage, key: bool, now: i64, cx: &App) -> String {
    if key {
        return match usage.spent {
            None => tr("No spending recorded", cx).to_string(),
            Some(spent) => tr_with("{amount} in 30 days", &[("amount", &format!("${spent:.2}"))], cx).to_string(),
        };
    }
    let read = usage.read_at.map(|at| tr_with("read {time}", &[("time", &ago(at, now))], cx).to_string()).unwrap_or_default();
    match &usage.error {
        Some(error) if read.is_empty() => error.clone(),
        Some(error) => format!("{read} · {error}"),
        None if usage.windows.is_empty() => tr("No limits reported", cx).to_string(),
        None => read,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui_kit::{Context, KeyUpEvent, Keystroke, Render, TestAppContext, VisualTestContext, point, size};
    use serde_json::json;

    use super::super::accounts::Period;
    use super::*;

    #[test]
    fn an_account_is_left_at_its_own_percent_or_the_shared_one_and_never_while_switching_is_off() {
        let limits = |shared: &str| json!({"switch_at_percent": shared, "switch_at": {"anthropic": {"max": 60}}});
        assert_eq!(switch_percent(&limits("90"), "anthropic", "max"), (60., true));
        assert_eq!(switch_percent(&limits("90"), "anthropic", "team"), (90., false));
        assert_eq!(switch_percent(&limits("0"), "anthropic", "max"), (0., false));
    }

    #[test]
    fn the_line_stands_where_the_pointer_is_and_never_at_nothing() {
        let bounds = Bounds { origin: point(px(100.), px(0.)), size: size(px(200.), px(40.)) };
        assert_eq!(percent_at(bounds, px(200.)), 50.);
        assert_eq!(percent_at(bounds, px(0.)), 1.);
        assert_eq!(percent_at(bounds, px(900.)), 100.);
        assert_eq!(keyed("left", 1.), Some(1.));
        assert_eq!(keyed("pageup", 95.), Some(100.));
        assert_eq!(keyed("a", 95.), None);
    }

    #[gpui_kit::test]
    fn an_account_says_when_its_limits_were_read_why_they_were_not_or_what_its_key_spent(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        let windows = || vec![Period { window: "5h".into(), used: 42., resets_at: None }, Period { window: "week".into(), used: 61., resets_at: None }];
        let usage = Usage { windows: windows(), read_at: Some(0), ..Usage::default() };
        assert_eq!(peak(Some(&usage)), 61.);
        cx.update(|cx| {
            let note = |usage: &Usage, key| usage_note(usage, key, 3_600_000, cx);
            assert_eq!(note(&usage, false), "read 1 h ago");
            assert_eq!(note(&Usage { error: Some("Usage request failed (429).".into()), ..usage.clone() }, false), "read 1 h ago · Usage request failed (429).");
            assert_eq!(note(&Usage::default(), false), "No limits reported");
            assert_eq!(note(&Usage { spent: Some(12.4), ..Usage::default() }, true), "$12.40 in 30 days");
            assert_eq!(note(&Usage::default(), true), "No spending recorded");
        });
    }

    type Saves = Rc<RefCell<Vec<(f32, async_channel::Sender<Result<(), String>>)>>>;

    struct Shown {
        percent: Rc<Cell<f32>>,
        saves: Saves,
    }

    impl Render for Shown {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let saves = self.saves.clone();
            let save: Save = Rc::new(move |at, cx| {
                let (done, saved) = async_channel::bounded(1);
                saves.borrow_mut().push((at, done));
                cx.spawn(async move |_| saved.recv().await.unwrap())
            });
            let usage = Usage { windows: vec![Period { window: "5h".into(), used: 42., resets_at: None }], ..Usage::default() };
            div().size_full().child(bars("max", &usage, (self.percent.get(), true), 0, false, save, window, cx))
        }
    }

    #[gpui_kit::test]
    fn keys_pressed_while_the_line_is_saved_are_saved_after_it(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        let (percent, saves) = (Rc::new(Cell::new(90.)), Saves::default());
        let shown = Shown { percent: percent.clone(), saves: saves.clone() };
        let (_, cx) = cx.add_window_view(|window, cx| {
            crate::look::install(crate::look::Choice::default(), window, cx);
            shown
        });
        cx.update(|window, cx| window.focus_next(cx));
        let press = |cx: &mut VisualTestContext| {
            let keystroke = Keystroke::parse("right").unwrap();
            cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
            cx.simulate_event(KeyUpEvent { keystroke });
        };
        (0..5).for_each(|_| press(cx));
        let sent = || saves.borrow().iter().map(|(at, _)| *at).collect::<Vec<_>>();
        assert_eq!(sent(), [91.]);
        let answer = |cx: &mut VisualTestContext, result| {
            let (at, done) = saves.borrow_mut().remove(0);
            if result == Ok(()) {
                percent.set(at);
            }
            done.try_send(result).unwrap();
            cx.run_until_parked();
        };
        answer(cx, Ok(()));
        assert_eq!(sent(), [95.]);
        answer(cx, Ok(()));
        assert!(saves.borrow().is_empty());
        // A save that fails puts the line back.
        press(cx);
        answer(cx, Err("no".into()));
        press(cx);
        assert_eq!(sent(), [96.]);
    }
}
