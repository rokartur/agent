//! A day, a time of day, or both, in the segments of Chromium's `<input type="date">`, `"time"` and `"datetime-local"`,
//! with the calendar and the columns of times it opens.
//!
//! ```ignore
//! let day = cx.new(|cx| DateState::new(Kind::Date, "2027-01-02", cx));
//! cx.subscribe_in(&day, window, |this, day, event: &DateEvent, window, cx| …);
//! DateField::new(&day, "Day").labelled()
//! ```

mod picker;

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Context, Div, Edges, ElementOutline, Entity, EventEmitter, FocusHandle, Focusable, Keystroke, MouseButton, Pixels, Role, SharedString, Stateful, Window, div, px};
use jiff::civil::{Date, DateTime, Time};

use super::input::{Field, field_methods, frame, inner_style};
use super::overlay::Initial;
use super::popover::Popover;
use crate::i18n::{self, tr};
use crate::look::{color, fade, look};
use crate::ui::icons::chromium;
use picker::Picker;

/// What the field asks for, and the form of its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `2027-01-02`
    Date,
    /// `09:05`
    Time,
    /// `2027-01-02T09:05`
    DateTime,
}

pub enum DateEvent {
    /// Its value is another one. While a segment is empty, or the day does not exist, the value is empty.
    Change,
    Enter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Day,
    Month,
    Year,
    /// 1 to 12 where a day has two halves, else 0 to 23.
    Hour,
    Minute,
    /// AM is 0, PM is 1.
    Half,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Part::Day => "Day",
            Part::Month => "Month",
            Part::Year => "Year",
            Part::Hour => "Hours",
            Part::Minute => "Minutes",
            Part::Half => "AM/PM",
        }
    }
}

/// A segment, or what is written between two of them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Part(Part),
    Between(String),
}

/// How the language writes a moment of `kind`: its segments in their order.
fn pieces(kind: Kind, tag: &str) -> Vec<Piece> {
    // Every number of this one is another segment.
    let day = i18n::figures(Date::constant(3333, 11, 22), tag);
    formed(kind, tag, [&day, &i18n::locale_clock(Time::constant(13, 44, 0, 0), tag)])
}

fn formed(kind: Kind, tag: &str, [day, time]: [&str; 2]) -> Vec<Piece> {
    let mut pieces = Vec::new();
    if kind != Kind::Time {
        cut(day, "", &mut pieces);
    }
    if kind == Kind::DateTime {
        let blank = match tag.split('-').next().unwrap_or_default() {
            "fr" | "sv" | "ja" | "ko" | "zh" => " ",
            _ => ", ",
        };
        pieces.push(Piece::Between(blank.into()));
    }
    if kind != Kind::Date {
        cut(time, i18n::half(true, tag), &mut pieces);
    }
    pieces
}

fn cut(written: &str, half: &str, pieces: &mut Vec<Piece>) {
    let mut rest = written;
    while let Some(first) = rest.chars().next() {
        let digits = rest.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(rest.len());
        let (part, long) = match &rest[..digits] {
            "3333" | "33" => (Part::Year, digits),
            "11" => (Part::Month, 2),
            "22" => (Part::Day, 2),
            "1" | "13" | "01" => (Part::Hour, digits),
            "44" => (Part::Minute, 2),
            _ if !half.is_empty() && rest.starts_with(half) => (Part::Half, half.len()),
            _ => {
                match pieces.last_mut() {
                    Some(Piece::Between(text)) => text.push(first),
                    _ => pieces.push(Piece::Between(first.into())),
                }
                rest = &rest[first.len_utf8()..];
                continue;
            }
        };
        pieces.push(Piece::Part(part));
        rest = &rest[long..];
    }
}

fn day_in(values: &mut [Option<i16>; 6], day: Date) {
    values[Part::Year as usize] = Some(day.year());
    values[Part::Month as usize] = Some(day.month().into());
    values[Part::Day as usize] = Some(day.day().into());
}

fn time_in(values: &mut [Option<i16>; 6], time: Time, twelve: bool) {
    let hour = i16::from(time.hour());
    values[Part::Hour as usize] = Some(if twelve { (hour + 11) % 12 + 1 } else { hour });
    values[Part::Minute as usize] = Some(time.minute().into());
    values[Part::Half as usize] = twelve.then_some(hour / 12);
}

pub struct DateState {
    kind: Kind,
    tag: String,
    pieces: Vec<Piece>,
    /// By `Part`, none for one that is empty.
    values: [Option<i16>; 6],
    focus: FocusHandle,
    parts: [FocusHandle; 6],
    /// The digits typed into the segment since it has the focus.
    typed: String,
    picker: Option<Picker>,
    place: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<DateEvent> for DateState {}

impl Focusable for DateState {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DateState {
    pub fn new(kind: Kind, value: &str, cx: &mut Context<DateState>) -> DateState {
        let tag = i18n::formats(cx);
        // The tests have the same order on every computer.
        let own = (!cfg!(test)).then(|| i18n::system_forms(&tag)).flatten();
        let own = own.map(|(own, [day, time])| (formed(kind, &own, [&day, &time]), own));
        let whole = pieces(kind, &tag);
        let parts = |pieces: &[Piece]| pieces.iter().filter(|piece| matches!(piece, Piece::Part(part) if *part != Part::Half)).count();
        // Digits of another script are not understood.
        let (pieces, tag) = own.filter(|(own, _)| parts(own) == parts(&whole)).unwrap_or((whole, tag));
        let state = DateState {
            kind,
            pieces,
            tag,
            values: [None; 6],
            focus: cx.focus_handle(),
            parts: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            typed: String::new(),
            picker: None,
            place: Rc::default(),
        };
        DateState { values: state.parsed(value).unwrap_or_default(), ..state }
    }

    /// Its value as the kind writes it, or "" while it has none.
    pub fn value(&self) -> String {
        self.read().unwrap_or_default()
    }

    pub fn set_value(&mut self, value: &str, cx: &mut Context<DateState>) {
        if self.value() != value {
            self.typed.clear();
            self.values = self.parsed(value).unwrap_or_default();
            cx.notify();
        }
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// Takes the focus and what was typed elsewhere to begin an answer.
    pub fn start(&mut self, letter: &str, window: &mut Window, cx: &mut Context<DateState>) {
        if let (Some(part), Some(letter)) = (self.order().first().copied(), letter.chars().next()) {
            self.parts[part as usize].focus(window, cx);
            self.typed(part, letter, window, cx);
        }
    }

    fn twelve(&self) -> bool {
        self.pieces.contains(&Piece::Part(Part::Half))
    }

    fn of(&self, part: Part) -> Option<i16> {
        self.values[part as usize]
    }

    fn day(&self) -> Option<Date> {
        Date::new(self.of(Part::Year)?, self.of(Part::Month)? as i8, self.of(Part::Day)? as i8).ok()
    }

    fn time(&self) -> Option<Time> {
        let hour = self.of(Part::Hour)?;
        let hour = if self.twelve() { hour % 12 + self.of(Part::Half)? * 12 } else { hour };
        Time::new(hour as i8, self.of(Part::Minute)? as i8, 0, 0).ok()
    }

    fn read(&self) -> Option<String> {
        let clock = |time: Time| time.strftime("%H:%M").to_string();
        Some(match self.kind {
            Kind::Date => self.day()?.to_string(),
            Kind::Time => clock(self.time()?),
            Kind::DateTime => format!("{}T{}", self.day()?, clock(self.time()?)),
        })
    }

    /// The segments' values for `value`, none for a text that is no such value.
    fn parsed(&self, value: &str) -> Option<[Option<i16>; 6]> {
        let mut values = [None; 6];
        match self.kind {
            Kind::Date => day_in(&mut values, value.parse().ok()?),
            Kind::Time => time_in(&mut values, value.parse().ok()?, self.twelve()),
            Kind::DateTime => {
                let at: DateTime = value.parse().ok()?;
                day_in(&mut values, at.date());
                time_in(&mut values, at.time(), self.twelve());
            }
        }
        Some(values)
    }

    /// Does `change` and says so when the value is another one after it.
    fn change(&mut self, cx: &mut Context<DateState>, change: impl FnOnce(&mut DateState)) {
        let before = self.value();
        change(self);
        if self.value() != before {
            cx.emit(DateEvent::Change);
        }
        cx.notify();
    }

    fn range(&self, part: Part) -> (i16, i16) {
        match part {
            Part::Day => (1, 31),
            Part::Month => (1, 12),
            Part::Year => (1, 9999),
            Part::Hour if self.twelve() => (1, 12),
            Part::Hour => (0, 23),
            Part::Minute => (0, 59),
            Part::Half => (0, 1),
        }
    }

    fn order(&self) -> Vec<Part> {
        let part = |piece: &Piece| if let Piece::Part(part) = piece { Some(*part) } else { None };
        self.pieces.iter().filter_map(part).collect()
    }

    fn go(&mut self, from: Part, by: isize, window: &mut Window, cx: &mut Context<DateState>) {
        let order = self.order();
        let at = order.iter().position(|part| *part == from).unwrap_or_default();
        if let Some(to) = at.checked_add_signed(by).and_then(|to| order.get(to)) {
            self.typed.clear();
            self.parts[*to as usize].focus(window, cx);
            cx.notify();
        }
    }

    fn step(&mut self, part: Part, up: bool, cx: &mut Context<DateState>) {
        let (least, most) = self.range(part);
        let next = match self.of(part) {
            Some(value) if up => {
                if value >= most {
                    least
                } else {
                    value + 1
                }
            }
            Some(value) => {
                if value <= least {
                    most
                } else {
                    value - 1
                }
            }
            None if part == Part::Year => jiff::Zoned::now().year(),
            None => {
                if up {
                    least
                } else {
                    most
                }
            }
        };
        self.typed.clear();
        self.change(cx, |state| state.values[part as usize] = Some(next));
    }

    fn typed(&mut self, part: Part, letter: char, window: &mut Window, cx: &mut Context<DateState>) -> bool {
        if part == Part::Half {
            let half = (0..2).find(|half| i18n::half(*half == 1, &self.tag).to_lowercase().starts_with(letter.to_ascii_lowercase()));
            if let Some(half) = half {
                self.change(cx, |state| state.values[part as usize] = Some(half));
            }
            return half.is_some();
        }
        if !letter.is_ascii_digit() {
            return false;
        }
        let (least, most) = self.range(part);
        let long = most.to_string().len();
        if self.typed.len() < long {
            self.typed.push(letter);
        }
        let value: i16 = self.typed.parse().unwrap_or_default();
        self.change(cx, |state| state.values[part as usize] = (value >= least).then_some(value.min(most)));
        // A year may have more digits in Chromium, where typing one never moves on.
        if part != Part::Year && (self.typed.len() >= long || value * 10 > most) {
            self.go(part, 1, window, cx);
        }
        true
    }

    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<DateState>) -> bool {
        // The indicator has its own keys.
        let Some(part) = self.order().into_iter().find(|part| self.parts[*part as usize].is_focused(window)) else { return false };
        let modifiers = stroke.modifiers;
        let plain = !modifiers.modified();
        match stroke.key.as_str() {
            "down" if modifiers.alt => self.open(window, cx),
            "space" | "f4" if plain => self.open(window, cx),
            "enter" if plain => cx.emit(DateEvent::Enter),
            "left" if plain => self.go(part, -1, window, cx),
            "right" if plain => self.go(part, 1, window, cx),
            "up" if plain => self.step(part, true, cx),
            "down" if plain => self.step(part, false, cx),
            "backspace" | "delete" if plain => {
                self.typed.clear();
                self.change(cx, |state| state.values[part as usize] = None);
            }
            _ if modifiers.platform || modifiers.control || modifiers.alt => return false,
            _ => {
                let Some(text) = &stroke.key_char else { return false };
                let mut letters = text.chars();
                let (Some(letter), None) = (letters.next(), letters.next()) else {
                    // An input method gives the whole value at once.
                    let Some(values) = self.parsed(text) else { return false };
                    self.typed.clear();
                    self.change(cx, |state| state.values = values);
                    return true;
                };
                return self.typed(part, letter, window, cx);
            }
        }
        true
    }
}

/// `.sb-input` and the kit's field dress the same inside: the segments, and the icon that opens the picker.
pub fn inside(state: &Entity<DateState>, disabled: bool, size: f32, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let this = state.read(cx);
    if this.focus.is_focused(window) {
        // A press beside the segments, or on the label, goes to the first one.
        let first = this.order().first().map(|part| this.parts[*part as usize].clone());
        window.defer(cx, move |window, cx| first.into_iter().for_each(|first| first.focus(window, cx)));
    }
    let this = state.read(cx);
    let (open, place, focus) = (this.picker.is_some(), this.place.clone(), this.focus.clone());
    let look = look(cx);
    // `light-dark(WindowText, white)`, and the ring's.
    let ink = if look.dark { gpui_kit::white() } else { gpui_kit::black() };
    let outline = if look.dark { gpui_kit::white() } else { look.focus_outline };
    let marked = if look.dark { color::hsla([0.6, 200. / 255., 1., 1.]) } else { color::hsla([128. / 255., 188. / 255., 254. / 255., 0.6]) };
    let pieces: Vec<_> = this
        .pieces
        .iter()
        .map(|piece| match piece {
            Piece::Between(text) => div().whitespace_nowrap().child(SharedString::from(text.clone())).into_any_element(),
            Piece::Part(part) => {
                let (part, handle) = (*part, this.parts[*part as usize].clone());
                let (least, most) = this.range(part);
                let shown = match (this.of(part), part) {
                    (Some(half), Part::Half) => i18n::half(half == 1, &this.tag).to_string(),
                    (Some(year), Part::Year) => format!("{year:04}"),
                    (Some(value), _) => format!("{value:02}"),
                    (None, Part::Day) => "dd".into(),
                    (None, Part::Month) => "mm".into(),
                    (None, Part::Year) => "yyyy".into(),
                    (None, _) => "--".into(),
                };
                let on = handle.is_focused(window) && !disabled;
                let pressed = state.clone();
                div()
                    .id(part.name())
                    .role(Role::SpinButton)
                    .aria_label(tr(part.name(), cx))
                    .aria_value(shown.clone())
                    .aria_min_numeric_value(least.into())
                    .aria_max_numeric_value(most.into())
                    .when(!disabled, |segment| segment.track_focus(&handle))
                    .px(px(1.))
                    .whitespace_nowrap()
                    .relative()
                    .when(on, |segment| segment.text_color(gpui_kit::black()).child(div().absolute().left_0().right_0().top(px(1.5)).h(px(16.5)).bg(marked)))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        if !disabled {
                            pressed.update(cx, |state, _| state.typed.clear());
                            handle.focus(window, cx);
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    })
                    .child(shown)
                    .into_any_element()
            }
        })
        .collect();
    let (time, name) = match this.kind {
        Kind::Date => (false, "Show date picker"),
        Kind::Time => (true, "Show time picker"),
        Kind::DateTime => (false, "Show local date and time picker"),
    };
    let changes = state.clone();
    let shown = state.clone();
    let name = tr(name, cx);
    let opens = Popover::new(("picker", state.entity_id()))
        .open(open)
        .on_change(move |open, window, cx| {
            changes.update(cx, |state, cx| if open { state.open(window, cx) } else { state.close(cx) });
        })
        .anchor(place.get())
        .offset(0.)
        .initial_focus(state.read(cx).picker.as_ref().map_or(Initial::First, Picker::starts))
        .name(name.clone())
        .p(px(0.))
        .border_0()
        .min_w(px(0.))
        .max_w(px(400.))
        .rounded(px(2.))
        .bg(picker::ground(cx))
        .content(move |_, window, cx| picker::draw(&shown, window, cx))
        .trigger(move |trigger| {
            // Chromium's calendar is a drawing of 24:24 in a picture of 16:15.
            let (width, glyph, pad) = if time { (size * 1.05, size * 1.05, 3.) } else { (size, size * 15. / 16., 2.) };
            div()
                .id("indicator")
                .debug_selector(|| "date-indicator".into())
                .role(Role::Button)
                .aria_label(name)
                .track_focus(&trigger.focus.tab_stop(true))
                .focus_visible(move |mut style| {
                    style.outline = Some(ElementOutline { width: px(2.), offset: px(-2.), color: outline, ..ElementOutline::default() });
                    style
                })
                .flex()
                .flex_none()
                .justify_center()
                .w(px(width + 2. * pad))
                .h(px(width + 2. * pad))
                .pt(px(pad))
                .when(time, |indicator| indicator.ml(px(8.)))
                .text_color(ink)
                .child(chromium(if time { "time" } else { "calendar" }, glyph))
        });
    let (keys, noted) = (state.clone(), place);
    div()
        .id("date")
        .role(Role::Group)
        .key_context("DateInput")
        .when(!disabled, |field| field.track_focus(&focus))
        .on_key_down(move |event, window, cx| {
            if keys.update(cx, |state, cx| state.key(&event.keystroke, window, cx)) {
                cx.stop_propagation();
                window.prevent_default();
            }
        })
        .on_prepaint(move |bounds, _, _| noted.set(bounds))
        .relative()
        .flex()
        .flex_1()
        .items_center()
        .min_w_0()
        .child(div().flex().flex_1().min_w_0().overflow_hidden().children(pieces))
        // `visibility: hidden`: a field that is off keeps the icon's room.
        .child(if disabled { div().into_any_element() } else { opens.into_any_element() })
}

#[derive(IntoElement)]
pub struct DateField {
    state: Entity<DateState>,
    field: Field,
}

field_methods!(
    #[allow(dead_code, reason = "those of every field; a date has no use for some yet")]
    DateField
);

impl DateField {
    pub fn new(state: &Entity<DateState>, label: impl Into<SharedString>) -> DateField {
        DateField { state: state.clone(), field: Field { label: label.into(), ..Field::default() } }
    }
}

impl RenderOnce for DateField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let edges = Edges { left: px(12.), right: px(12.), ..Edges::default() };
        let style = inner_style(&self.field, edges, cx);
        let size = style.text.font_size.map_or(px(14.), |size| size.to_pixels(window.rem_size()));
        let mut inside = inside(&self.state, self.field.disabled, f32::from(size), window, cx).aria_label(self.field.label.clone());
        inside.style().refine(&style);
        if self.field.disabled {
            // The engine halves only the text of the kit's own fields.
            inside = inside.text_color(fade(look(cx).foreground, 0.45));
        }
        let focus = self.state.focus_handle(cx);
        frame(self.state.entity_id(), self.field, &focus, 32., inside, window, cx).data("value", self.state.read(cx).value())
    }
}

#[cfg(test)]
mod tests;
