//! What a date or time field opens: Chromium's calendar with its list of months, and its columns of times, in the sizes and
//! colors of `calendar_picker.css` and `time_picker.css`. They are not the interface's, since Chromium draws them itself.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, ElementOutline, Entity, FocusHandle, FontWeight, Hsla, Keystroke, MouseButton, Role, ScrollEvent, SharedString, Stateful, Window, div, px, rgb, rgba,
};
use jiff::ToSpan as _;
use jiff::civil::{Date, Time};

use super::{DateState, Kind, Part};
use crate::i18n::{self, tr};
use crate::look::{look, text};
use crate::ui::icons::chromium;
use crate::ui::kit::overlay::{Close, Initial};

const CELL: f32 = 28.;
/// A row of the time columns, and of the list of years.
const TIME: f32 = 36.;
const YEAR: f32 = 25.;
/// How much taller the year is whose months show.
const MONTHS: f32 = 103.;

const COLUMNS: [Part; 3] = [Part::Hour, Part::Minute, Part::Half];

pub struct Picker {
    /// The value it opened with, and the day and time that showed then.
    before: String,
    opened: (Date, Time),
    day: Date,
    time: Time,
    /// The first day of the month that shows.
    month: Date,
    /// The year whose months show instead of the days, the year the list began at, and how far it scrolled from there.
    years: Option<(i16, i16, f32)>,
    /// How far the hours and minutes scrolled.
    scrolled: [f32; 2],
    table: FocusHandle,
    columns: [FocusHandle; 3],
    starts: Initial,
}

impl Picker {
    pub fn starts(&self) -> Initial {
        self.starts.clone()
    }

    fn put(&mut self, column: usize, row: i16, twelve: bool) {
        let (hour, minute) = (i16::from(self.time.hour()), i16::from(self.time.minute()));
        let (hour, minute) = match COLUMNS[column] {
            Part::Hour if twelve => (hour / 12 * 12 + row, minute),
            Part::Hour => (row, minute),
            Part::Minute => (hour, row),
            _ => (hour % 12 + row * 12, minute),
        };
        self.time = Time::new(hour as i8, minute as i8, 0, 0).unwrap_or(self.time);
    }

    fn choose(&mut self, day: Date) {
        (self.day, self.month) = (day, day.first_of_month());
    }

    /// Another month, with the same day of it chosen, or its last one.
    fn turn(&mut self, months: i32) {
        if let Ok(month) = self.month.checked_add(months.months()) {
            let day = month.with().day(self.day.day().min(month.days_in_month())).build();
            (self.month, self.day) = (month, day.unwrap_or(month));
        }
    }
}

/// The row of a column that `time` is in.
fn row(time: Time, column: usize, twelve: bool) -> i16 {
    match COLUMNS[column] {
        Part::Hour if twelve => i16::from(time.hour()) % 12,
        Part::Hour => time.hour().into(),
        Part::Minute => time.minute().into(),
        _ => i16::from(time.hour()) / 12,
    }
}

/// How many rows a column has before it begins again.
fn rows(column: usize, twelve: bool) -> i16 {
    match COLUMNS[column] {
        Part::Hour => {
            if twelve {
                12
            } else {
                24
            }
        }
        Part::Minute => 60,
        _ => 2,
    }
}

/// How far a turning column scrolls to show the row `at` whole, from where it is now: the shorter way round.
pub(super) fn seen(scrolled: f32, at: i16, count: i16) -> f32 {
    let (view, whole) = (248. - TIME, f32::from(count) * TIME);
    // The row's nearest place to the middle of what shows.
    let middle = scrolled + view / 2.;
    let top = f32::from(at) * TIME + ((middle - f32::from(at) * TIME) / whole).round() * whole;
    scrolled.clamp(top - view, top)
}

impl DateState {
    pub(super) fn open(&mut self, window: &Window, cx: &mut Context<DateState>) {
        if self.picker.is_some() {
            return;
        }
        let now = jiff::Zoned::now();
        let opened = (self.day().unwrap_or(now.date()), self.time().unwrap_or(now.time().with().second(0).subsec_nanosecond(0).build().unwrap_or_default()));
        let table = cx.focus_handle();
        let columns = std::array::from_fn(|_| cx.focus_handle());
        let column = COLUMNS.iter().position(|part| self.parts[*part as usize].is_focused(window));
        let starts = match self.kind {
            Kind::Date => table.clone(),
            Kind::Time => columns[column.unwrap_or(0)].clone(),
            Kind::DateTime => column.map_or(&table, |column| &columns[column]).clone(),
        };
        self.typed.clear();
        self.picker = Some(Picker {
            before: self.value(),
            opened,
            day: opened.0,
            time: opened.1,
            month: opened.0.first_of_month(),
            years: None,
            scrolled: [0.; 2],
            table,
            columns,
            starts: Initial::This(starts),
        });
        cx.notify();
    }

    pub(super) fn close(&mut self, cx: &mut Context<DateState>) {
        self.picker = None;
        cx.notify();
    }

    /// Changes what the picker shows; `writes` puts it into the field too.
    fn pick(&mut self, writes: bool, cx: &mut Context<DateState>, change: impl FnOnce(&mut Picker)) {
        let Some(picker) = &mut self.picker else { return };
        change(picker);
        let (day, time, twelve) = (picker.day, picker.time, self.twelve());
        if writes {
            self.change(cx, |state| {
                if state.kind != Kind::Time {
                    super::day_in(&mut state.values, day);
                }
                if state.kind != Kind::Date {
                    super::time_in(&mut state.values, time, twelve);
                }
            });
        }
        cx.notify();
    }

    /// Escape takes back what was picked, and closes when nothing was.
    fn back(&mut self, cx: &mut Context<DateState>) -> bool {
        let Some(picker) = &mut self.picker else { return false };
        if (picker.day, picker.time) == picker.opened {
            return false;
        }
        picker.choose(picker.opened.0);
        (picker.time, picker.scrolled) = (picker.opened.1, [0.; 2]);
        let before = picker.before.clone();
        let values = self.parsed(&before).unwrap_or_default();
        self.change(cx, |state| state.values = values);
        true
    }

    fn table_key(&mut self, stroke: &Keystroke, cx: &mut Context<DateState>) -> bool {
        let Some(picker) = &self.picker else { return false };
        let day = picker.day;
        let to = |days: i64| day.checked_add(days.days()).unwrap_or(day);
        let next = match stroke.key.as_str() {
            _ if stroke.modifiers.modified() => return false,
            "left" => to(-1),
            "right" => to(1),
            "up" => to(-7),
            "down" => to(7),
            "home" => {
                if day.day() > 1 {
                    day.first_of_month()
                } else {
                    to(-1).first_of_month()
                }
            }
            "end" => to(1).last_of_month(),
            "pageup" | "pagedown" => {
                self.pick(true, cx, |picker| picker.turn(if stroke.key == "pageup" { -1 } else { 1 }));
                return true;
            }
            "enter" => {
                self.pick(true, cx, |_| {});
                self.close(cx);
                return true;
            }
            _ => return false,
        };
        self.pick(true, cx, |picker| picker.choose(next));
        true
    }

    fn column_key(&mut self, column: usize, stroke: &Keystroke, window: &mut Window, cx: &mut Context<DateState>) -> bool {
        let twelve = self.twelve();
        let Some(picker) = &self.picker else { return false };
        let (now, count) = (row(picker.time, column, twelve), rows(column, twelve));
        let next = match stroke.key.as_str() {
            _ if stroke.modifiers.modified() => return false,
            "up" => (now + count - 1) % count,
            "down" => (now + 1) % count,
            "home" => 0,
            "end" => count - 1,
            "left" | "right" => {
                let to = if stroke.key == "left" { column.checked_sub(1) } else { Some(column + 1).filter(|to| *to < if twelve { 3 } else { 2 }) };
                if let Some(to) = to {
                    picker.columns[to].focus(window, cx);
                }
                return true;
            }
            "enter" => {
                self.pick(true, cx, |_| {});
                self.close(cx);
                return true;
            }
            _ => return false,
        };
        self.pick(true, cx, |picker| {
            picker.put(column, next, twelve);
            let opened = row(picker.opened.1, column, twelve);
            if let Some(scrolled) = picker.scrolled.get_mut(column) {
                *scrolled = seen(*scrolled, (next - opened).rem_euclid(count), count);
            }
        });
        true
    }
}

struct Paint {
    ground: Hsla,
    ink: Hsla,
    /// The days of the months around.
    faint: Hsla,
    today: Hsla,
    chosen: (Hsla, Hsla),
    over: (Hsla, Hsla, Hsla),
    button_over: Hsla,
    link: Hsla,
    line: Hsla,
    ring: (f32, Hsla),
}

fn paint(cx: &App) -> Paint {
    if look(cx).dark {
        let (ground, white) = (rgb(0x3b3b3b).into(), gpui_kit::white());
        let line = rgb(0x858585).into();
        let over = (rgb(0xd1e6ff).into(), ground, white);
        Paint {
            ground,
            ink: white,
            faint: white,
            today: rgb(0x767676).into(),
            chosen: (rgb(0x99c8ff).into(), ground),
            over,
            button_over: rgb(0x545454).into(),
            link: rgb(0x99c8ff).into(),
            line,
            ring: (1., white),
        }
    } else {
        let (ink, over) = (rgb(0x101010).into(), rgba(0x0075ff4d).into());
        Paint {
            ground: gpui_kit::white(),
            ink,
            faint: rgb(0x767676).into(),
            today: rgb(0x767676).into(),
            chosen: (rgb(0x0075ff).into(), gpui_kit::white()),
            over: (over, ink, gpui_kit::black()),
            button_over: over,
            link: rgb(0x0078d4).into(),
            line: rgb(0xbfbfbf).into(),
            ring: (2., look(cx).focus_outline),
        }
    }
}

pub fn ground(cx: &App) -> Hsla {
    paint(cx).ground
}

pub fn draw(state: &Entity<DateState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let this = state.read(cx);
    let (kind, twelve) = (this.kind, this.twelve());
    let line = paint(cx).line;
    let back = state.clone();
    let whole = text(div(), 400, 12., 16.).id("chooser").font(look(cx).sans.clone()).relative().flex().text_color(paint(cx).ink).cursor_default().on_action(move |_: &Close, _, cx| {
        if !back.update(cx, |state, cx| state.back(cx)) {
            cx.propagate();
        }
    });
    let shown = match kind {
        Kind::Date => whole.child(calendar(state, cx).w(px(218.)).h(px(281.)).border_1().border_color(line).rounded(px(2.))),
        Kind::Time => whole.child(times(state, window, cx).h(px(260.)).border_1().border_color(line)),
        Kind::DateTime => {
            let columns = div().absolute().right(px(4.)).top(px(13.)).h(px(254.)).child(times(state, window, cx));
            let calendar = calendar(state, cx).w(px(217.)).h(px(280.)).border_r_1().border_color(line);
            whole.w(px(if twelve { 392. } else { 336. })).h(px(282.)).p(px(1.)).child(calendar).child(columns)
        }
    };
    shown.into_any_element()
}

/// A press on it does `act` to the state.
fn pressed(state: &Entity<DateState>, act: impl Fn(&mut DateState, &mut Context<DateState>) + 'static) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let state = state.clone();
    move |_, _, cx| state.update(cx, |state, cx| act(state, cx))
}

/// A button of the calendar: nothing around it until the pointer is on it.
fn button(id: &'static str, name: SharedString, window_line: Hsla, over: Hsla, cx: &App) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .tab_index(0)
        .focus_visible(outlined(paint(cx).ring))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(gpui_kit::transparent_black())
        .hover(move |style| style.bg(over).border_color(window_line))
}

fn outlined((width, color): (f32, Hsla)) -> impl FnOnce(gpui_kit::StyleRefinement) -> gpui_kit::StyleRefinement {
    move |mut style| {
        style.outline = Some(ElementOutline { width: px(width), offset: px(-width), color, ..ElementOutline::default() });
        style
    }
}

fn calendar(state: &Entity<DateState>, cx: &App) -> Div {
    let whole = div().relative().flex().flex_col().p(px(10.));
    let this = state.read(cx);
    let Some(picker) = &this.picker else { return whole };
    let (tag, paint, commits) = (this.tag.clone(), paint(cx), this.kind == Kind::Date);
    let written = |day: Date, template: &str| day.to_zoned(jiff::tz::TimeZone::system()).map(|day| i18n::date(&day, template, cx)).unwrap_or_default();
    let (years, edge) = (picker.years, paint.over.2);

    let title = div()
        .id("months")
        .role(Role::Button)
        .aria_label(SharedString::from(written(picker.month, "yMMMM")))
        .tab_index(0)
        .focus_visible(outlined(paint.ring))
        .flex()
        .items_center()
        .h(px(24.))
        .font_weight(FontWeight::BOLD)
        .when(years.is_some(), |title| title.opacity(0.7))
        .child(written(picker.month, "yMMMM"))
        .child(chromium("months", 7.).ml(px(4.)).mr(px(1.)))
        .on_click(pressed(state, |state, cx| state.pick(false, cx, |picker| picker.years = Some((picker.month.year(), picker.month.year(), 0.)))));
    let turns = |id: &'static str, name: &'static str, by: i32| {
        button(id, tr(name, cx), edge, paint.button_over, cx)
            .w(px(28.))
            .h(px(24.))
            .ml(px(4.))
            .when(years.is_some(), |button| button.invisible())
            .child(chromium(id, 16.))
            .on_click(pressed(state, move |state, cx| state.pick(true, cx, |picker| picker.turn(by))))
    };
    let head = div().flex().h(px(24.)).mb(px(10.)).child(div().flex().flex_1().child(title)).child(turns("previous", "Show previous month", -1)).child(turns("next", "Show next month", 1));
    if let Some((unfolded, from, scrolled)) = years {
        return whole.child(head).child(month_list(state, picker, unfolded, from, scrolled, &paint, &written, cx));
    }

    let first = i18n::first_weekday(&tag);
    let start = picker.month.checked_sub(i64::from(picker.month.weekday().since(first)).days()).unwrap_or(picker.month);
    let days: Vec<Date> = (0..42).filter_map(|day| start.checked_add(i64::from(day).days()).ok()).collect();
    let labels = days.iter().take(7).map(|day| div().w(px(CELL)).h(px(29.)).pt(px(1.)).line_height(px(CELL)).text_center().child(written(*day, "EEEEE")));
    let (today, on_table) = (jiff::Zoned::now().date(), picker.table.clone());
    let cells = days.iter().map(|day| {
        let (day, chosen) = (*day, *day == picker.day);
        let (over, over_ink, over_edge) = paint.over;
        div()
            .id(ElementId::Name(day.to_string().into()))
            .role(Role::GridCell)
            .aria_label(SharedString::from(written(day, "yMMMd")))
            .aria_selected(chosen)
            .flex()
            .size(px(CELL))
            .items_center()
            .justify_center()
            .rounded(px(2.))
            .border_1()
            .border_color(if day == today { paint.today } else { gpui_kit::transparent_black() })
            .text_color(if day.first_of_month() == picker.month { paint.ink } else { paint.faint })
            .when(chosen, |cell| cell.bg(paint.chosen.0).text_color(paint.chosen.1).font_weight(FontWeight::BOLD))
            .when(!chosen, |cell| cell.hover(move |style| style.bg(over).text_color(over_ink).border_color(over_edge)))
            .child(day.day().to_string())
            .on_click(pressed(state, move |state, cx| {
                state.pick(true, cx, |picker| picker.choose(day));
                if commits {
                    state.close(cx);
                }
            }))
    });
    let keys = state.clone();
    let grid = div()
        .id("days")
        .role(Role::Grid)
        .track_focus(&on_table.tab_stop(true))
        .on_key_down(move |event, _, cx| {
            if keys.update(cx, |state, cx| state.table_key(&event.keystroke, cx)) {
                cx.stop_propagation();
            }
        })
        .child(div().flex().children(labels))
        .child(div().flex().flex_wrap().w(px(7. * CELL)).children(cells));
    let foot = |id: &'static str, name: &'static str| {
        let named = tr(name, cx);
        button(id, named.clone(), edge, paint.button_over, cx).absolute().bottom(px(12.)).h(px(20.)).text_color(paint.link).child(named)
    };
    let clear = foot("clear", "Clear").left(px(20.)).on_click(pressed(state, |state, cx| {
        state.change(cx, |state| state.values = [None; 6]);
        state.close(cx);
    }));
    let now = foot("today", "Today").right(px(20.)).on_click(pressed(state, move |state, cx| {
        state.pick(true, cx, |picker| picker.choose(today));
        if commits {
            state.close(cx);
        }
    }));
    whole.child(head).child(grid).child(clear).child(now)
}

#[allow(clippy::too_many_arguments)]
fn month_list(state: &Entity<DateState>, picker: &Picker, unfolded: i16, from: i16, scrolled: f32, paint: &Paint, written: &impl Fn(Date, &str) -> String, cx: &App) -> AnyElement {
    let (today, near) = (jiff::Zoned::now().date().first_of_month(), (scrolled / YEAR).floor() as i16);
    let dark = look(cx).dark;
    let years = (from + near - 6..from + near + 12).filter(|year| (1..=9999).contains(year)).map(|year| {
        let top = f32::from(year - from) * YEAR - scrolled + if year > unfolded { MONTHS } else { 0. } - if from > unfolded { MONTHS } else { 0. };
        let label = div()
            .id(("year", year as usize))
            .role(Role::Button)
            .aria_label(SharedString::from(year.to_string()))
            .h(px(24.))
            .line_height(px(24.))
            .pl(px(8.))
            .mb(px(1.))
            .border_b_1()
            .border_color(rgb(0xcecece))
            .bg(if dark { paint.ground } else { rgb(0xefefef).into() })
            .child(year.to_string())
            .on_click(pressed(state, move |state, cx| {
                state.pick(false, cx, |picker| {
                    // The list stays where it is over the year that unfolds.
                    if let Some((unfolded, from, scrolled)) = &mut picker.years {
                        if (*unfolded < *from) != (year < *from) {
                            *scrolled += if year < *from { MONTHS } else { -MONTHS };
                        }
                        *unfolded = year;
                    }
                })
            }));
        let months = (year == unfolded).then(|| {
            let month = |at: i8| {
                let month = Date::constant(year, at, 1);
                let chosen = month == picker.day.first_of_month();
                let (over, over_ink, over_edge) = paint.over;
                div()
                    .id(("month", at as usize))
                    .role(Role::Button)
                    .aria_label(SharedString::from(written(month, "yMMMM")))
                    .tab_index(0)
                    .focus_visible(outlined(paint.ring))
                    .flex_1()
                    .h(px(32.))
                    .line_height(px(30.))
                    .text_center()
                    .rounded(px(2.))
                    .border_1()
                    .border_color(if month == today { paint.today } else { gpui_kit::transparent_black() })
                    .when(chosen, |cell| cell.bg(paint.chosen.0).text_color(paint.chosen.1).font_weight(FontWeight::BOLD))
                    .hover(move |style| style.bg(over).text_color(over_ink).border_color(over_edge))
                    .child(written(month, "MMM"))
                    .on_click(pressed(state, move |state, cx| {
                        state.pick(true, cx, |picker| {
                            let months = (i32::from(month.year()) - i32::from(picker.month.year())) * 12 + i32::from(month.month() - picker.month.month());
                            picker.turn(months);
                            picker.years = None;
                        });
                    }))
            };
            div().children((0..3).map(|row| div().flex().children((1..=4).map(|column| month(row * 4 + column)))))
        });
        div().absolute().left_0().right_0().top(px(top)).child(label).children(months)
    });
    let wheel = state.clone();
    div()
        .id("years")
        .relative()
        .h(px(227.))
        .w(px(7. * CELL))
        .overflow_hidden()
        .on_scroll(move |event: &ScrollEvent, window, cx| {
            let by = f32::from(event.delta.pixel_delta(window.line_height()).y);
            wheel.update(cx, |state, cx| state.pick(false, cx, |picker| picker.years.iter_mut().for_each(|(.., scrolled)| *scrolled -= by)));
            cx.stop_propagation();
        })
        .children(years)
        .into_any_element()
}

fn times(state: &Entity<DateState>, window: &Window, cx: &App) -> Div {
    let this = state.read(cx);
    let whole = div().flex().p(px(1.));
    let Some(picker) = &this.picker else { return whole };
    let (paint, twelve, dark) = (paint(cx), this.twelve(), look(cx).dark);
    let columns = (0..if twelve { 3 } else { 2 }).map(|column| {
        let (count, chosen) = (rows(column, twelve), row(picker.time, column, twelve));
        // The columns begin with what was chosen as it opened; the half of the day, which has two rows, does not turn.
        let opened = row(picker.opened.1, column, twelve);
        let scrolled = picker.scrolled.get(column).copied().unwrap_or_default();
        let handle = picker.columns[column].clone();
        let focused = handle.is_focused(window);
        let first = (scrolled / TIME).floor() as i16;
        let shown = if count > 2 { first..first + 8 } else { 0..2 };
        let cells = shown.map(|at| {
            let row = (opened + at).rem_euclid(count);
            let label = match COLUMNS[column] {
                Part::Half => i18n::half(row == 1, &this.tag).to_string(),
                Part::Hour if twelve && row == 0 => "12".into(),
                _ => format!("{row:02}"),
            };
            let on = row == chosen;
            let (over, over_ink, _) = paint.over;
            text(div(), 400, 14., 32.)
                .id(ElementId::Name(format!("{column}-{label}").into()))
                .debug_selector(|| format!("time-{column}-{label}"))
                .role(Role::ListBoxOption)
                .aria_label(SharedString::from(label.clone()))
                .aria_selected(on)
                .absolute()
                .top(px(f32::from(at) * TIME - scrolled))
                .w(px(52.))
                .h(px(TIME))
                .border_2()
                .border_color(match (on, focused, dark) {
                    (true, _, true) => gpui_kit::white(),
                    (true, true, false) => paint.ink,
                    _ => gpui_kit::transparent_black(),
                })
                .rounded(px(2.))
                .text_center()
                .when(on, |cell| cell.bg(paint.chosen.0).text_color(paint.chosen.1).font_weight(FontWeight::BOLD))
                .when(!on, |cell| cell.hover(move |style| style.bg(over).text_color(over_ink)))
                .child(label)
                .on_click(pressed(state, move |state, cx| state.pick(true, cx, |picker| picker.put(column, row, twelve))))
        });
        let (keys, wheel, press) = (state.clone(), state.clone(), handle.clone());
        div()
            .id(("column", column))
            .role(Role::ListBox)
            .aria_label(tr(COLUMNS[column].name(), cx))
            .track_focus(&handle.tab_stop(true))
            .relative()
            .m(px(2.))
            .w(px(52.))
            .h(px(248.))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| press.focus(window, cx))
            .on_key_down(move |event, window, cx| {
                if keys.update(cx, |state, cx| state.column_key(column, &event.keystroke, window, cx)) {
                    cx.stop_propagation();
                }
            })
            .on_scroll(move |event: &ScrollEvent, window, cx| {
                let by = f32::from(event.delta.pixel_delta(window.line_height()).y);
                wheel.update(cx, |state, cx| state.pick(false, cx, |picker| picker.scrolled.get_mut(column).into_iter().for_each(|scrolled| *scrolled -= by)));
                cx.stop_propagation();
            })
            .children(cells)
    });
    whole.children(columns)
}
